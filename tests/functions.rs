//! v1.6 Track 2: functions, `/function`, `/return`, `/schedule`, the load
//! and tick tags, `/execute if|unless function`, `/execute on` and
//! `/execute summon`, run in a headless game against Java 26.3
//! (`ServerFunctionManager`, `ExecutionContext`, `FunctionCommand`,
//! `ReturnCommand`, `ScheduleCommand`, `ExecuteCommand`). Messages come
//! from the 26.3 client's `en_us.json`; see
//! `docs/verification/2026-12-06-v1.6-track-2-functions.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::data::CommandStorage;
use voxelcraft::commands::function::{FunctionLibrary, Functions, Schedule};
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::entity::leash::Leash;
use voxelcraft::entity::mounts::MOB_VEHICLE;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::command_block::{self as cb, Kind, State};
use voxelcraft::world::redstone_blocks as r;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);
const SPAWN: IVec3 = IVec3::new(8, 150, 8);

/// A host "Ada" in an empty sky, with a function library.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    storage: CommandStorage,
    board: Scoreboard,
    functions: Functions,
    peaceful: bool,
    outputs: Vec<Output>,
}

const FUNCTIONS: &[(&str, &str)] = &[
    (
        "test:replace",
        concat!(
            "kill 00000001-0000-0002-0000-000300000004\n",
            "summon marker ~ ~ ~ {UUID:[I;1,2,3,4]}\n",
            "tag 00000001-0000-0002-0000-000300000004 add replacement",
        ),
    ),
    ("test:hello", "say hi"),
    ("test:two", "say two"),
    ("test:five", "return 5"),
    ("test:fails", "return fail"),
    ("test:none", "say nothing returned"),
    ("test:early", "return 1\nsay never"),
    ("test:rr", "say before\nreturn run function test:five\nsay never"),
    ("test:rr_data", "return run data get storage test v"),
    ("test:rr_fail", "return run kill @e[type=minecraft:ghast]"),
    ("test:rule", "gamerule random_tick_speed 17\nreturn run gamerule random_tick_speed"),
    ("test:mute", "gamerule send_command_feedback false\nreturn 0"),
    ("test:unmute", "gamerule log_admin_commands false\ngamerule send_command_feedback true\nreturn 1"),
    ("test:loop", "scoreboard players add #n c 1\nfunction test:loop"),
    ("test:greet", "$say hello $(name)\n$scoreboard players set #m c $(n)"),
    ("test:load", "say load"),
    ("test:tick", "say tick"),
    ("test:yes", "return 1"),
    ("test:no", "return 0"),
    ("test:count", "scoreboard players add #k c 1"),
    (
        "test:deep",
        "scoreboard players add #d c 1\nexecute if score #d c matches ..14999 run return run function test:deep",
    ),
];

const TAGS: &[(&str, &str)] = &[
    ("test:all", r#"{"values":["test:hello","test:two"]}"#),
    ("test:sums", r#"{"values":["test:five","test:yes"]}"#),
    ("minecraft:load", r#"{"values":["test:load"]}"#),
    ("minecraft:tick", r#"{"values":["test:tick"]}"#),
];

fn library() -> FunctionLibrary {
    let lib = FunctionLibrary::from_sources(
        FUNCTIONS.iter().map(|(a, b)| (a.to_string(), b.to_string())),
        TAGS.iter().map(|(a, b)| (a.to_string(), b.to_string())),
    );
    assert_eq!(lib.errors, Vec::<String>::new());
    lib
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
                && world.is_block_ticking(SPAWN)
        };
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
        let mut host = PlayerSession::new(PlayerId::HOST, FEET);
        host.operator = true;
        host.mode = GameMode::Creative;
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![("Ada", host)],
            storage: CommandStorage::default(),
            board: Scoreboard::default(),
            functions: Functions::new(library(), Schedule::default()),
            peaceful: false,
            outputs: Vec::new(),
        }
    }

    fn with_other_operator() -> Self {
        let mut g = Self::new();
        let mut bo = PlayerSession::new(PlayerId(1), FEET);
        bo.operator = true;
        g.players.push(("Bo", bo));
        g
    }

    fn server<R>(&mut self, f: impl FnOnce(&mut Server) -> R) -> R {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.storage = Some(&mut self.storage);
        server.scoreboard = Some(&mut self.board);
        server.functions = Some(&mut self.functions);
        server.peaceful = self.peaceful;
        let out = f(&mut server);
        self.outputs.append(&mut server.outputs);
        out
    }

    fn run_as(&mut self, level: PermissionLevel, line: &str) -> Reply {
        self.server(|s| s.run(0, level, line))
    }

    /// The feedback of a command that works.
    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run_as(PermissionLevel::Owners, line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    /// The first error line of one that doesn't.
    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run_as(PermissionLevel::Owners, line);
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked: {reply:?}")).clone()
    }

    /// The broadcast chat lines since the last call (`/say`).
    fn said(&mut self) -> Vec<String> {
        let lines = self.outputs.iter().filter_map(|o| o.broadcast().map(std::borrow::Cow::into_owned)).collect();
        self.outputs.clear();
        lines
    }

    fn score(&mut self, holder: &str) -> String {
        self.ok(&format!("scoreboard players get {holder} c"))
    }
}

#[test]
fn function_runs_with_java_feedback() {
    let mut g = Game::new();
    assert_eq!(g.ok("function test:hello"), "Running function test:hello");
    assert_eq!(g.said(), ["[Ada] hi"]);
    assert_eq!(g.ok("function #test:all"), "Running functions test:hello, test:two");
    assert_eq!(g.said(), ["[Ada] hi", "[Ada] two"]);
    assert_eq!(g.err("function test:missing"), "Unknown function test:missing");
    assert_eq!(g.err("function #test:missing"), "Can't find any functions for name test:missing");
    // `/function` needs level 2, as do `/return` and `/schedule`.
    for line in ["function test:hello", "return 1", "schedule clear test:hello"] {
        assert!(!g.run_as(PermissionLevel::All, line).errors.is_empty(), "{line}");
    }
    assert!(g.said().is_empty());
    // A function's commands give no feedback of their own.
    g.ok("scoreboard objectives add c dummy");
    assert_eq!(g.ok("function test:count"), "Running function test:count");
    assert_eq!(g.score("#k"), "#k has 1 [c]");
}

/// Java 26.4.1 FunctionCommand reports each return to the original
/// caller and broadcasts it, even though the function body is silent.
#[test]
fn function_returns_reach_other_operators_and_the_log() {
    let mut g = Game::with_other_operator();
    g.players.push(("Cy", PlayerSession::new(PlayerId(2), FEET)));
    g.server(|server| {
        let reply = server.run(0, PermissionLevel::Owners, "/function #test:sums");
        assert!(reply.errors.is_empty());
        assert_eq!(
            reply.feedback,
            ["Running functions test:five, test:yes", "Function test:five returned 5", "Function test:yes returned 1"]
        );
        let expected = reply.feedback.iter().map(|line| format!("[Ada: {line}]")).collect::<Vec<_>>();
        let messages = server.outputs.iter().filter_map(Output::chat).map(|(id, line)| {
            assert_eq!(id, PlayerId(1), "only the other operator hears it");
            line.into_owned()
        });
        assert_eq!(messages.collect::<Vec<_>>(), expected);
        assert_eq!(server.logged.iter().map(ToString::to_string).collect::<Vec<_>>(), expected);
    });
    g.rules.set("send_command_feedback", "false").unwrap();
    g.server(|server| {
        let reply = server.run(0, PermissionLevel::Owners, "function test:rr");
        assert!(reply.feedback.is_empty());
        assert!(server.outputs.iter().all(|o| o.chat().is_none()));
        assert_eq!(server.logged, ["[Ada: Running function test:rr]", "[Ada: Function test:rr returned 5]"]);
    });
    g.server(|server| {
        let reply = server.run_as_server(PermissionLevel::Owners, SPAWN, "function test:five");
        assert_eq!(reply.feedback, ["Running function test:five", "Function test:five returned 5"]);
        assert!(server.outputs.is_empty() && server.logged.is_empty());
    });
}

#[test]
fn a_function_can_change_who_hears_its_return_after_the_start_message() {
    let mut g = Game::with_other_operator();
    g.server(|server| {
        let muted = server.run(0, PermissionLevel::Owners, "function test:mute");
        assert_eq!(muted.feedback, ["Running function test:mute"]);
        let unmuted = server.run(0, PermissionLevel::Owners, "function test:unmute");
        assert_eq!(unmuted.feedback, ["Function test:unmute returned 1"]);
        let told = server.outputs.iter().filter_map(Output::chat).map(|(_, line)| line).collect::<Vec<_>>();
        assert_eq!(told, ["[Ada: Running function test:mute]", "[Ada: Function test:unmute returned 1]"]);
        assert_eq!(
            server.logged,
            [
                "[Ada: Running function test:mute]",
                "[Ada: Function test:mute returned 0]",
                "[Ada: Running function test:unmute]",
            ]
        );
    });
}

#[test]
fn gamerule_queries_are_private_and_writes_broadcast_once() {
    let mut g = Game::with_other_operator();
    g.server(|server| {
        let write = server.run(0, PermissionLevel::Owners, "/gamerule random_tick_speed 23");
        assert_eq!(write.feedback, ["Set random_tick_speed to 23"]);
        let read = server.run(0, PermissionLevel::Owners, "/gamerule random_tick_speed");
        assert_eq!(read.feedback, ["random_tick_speed = 23"]);
        assert_eq!(server.logged, ["[Ada: Set random_tick_speed to 23]"]);
        let told = server.outputs.iter().filter_map(Output::chat).collect::<Vec<_>>();
        assert_eq!(told, [(PlayerId(1), "[Ada: Set random_tick_speed to 23]".into())]);
        // Only the write needs applying on the game, without further chat.
        assert!(matches!(server.outputs.as_slice(), [Output::SilentWorld(..), Output::ChatText(..)]));
    });
}

/// GameRuleCommand returns each rule's numeric value independently of
/// success. A function can change a rule and read it in the same run.
#[test]
fn gamerule_values_reach_execute_store_and_return_run() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add c dummy");
    g.server(|server| {
        let store = "/execute store result score #r c store success score #ok c run gamerule";
        for (args, result) in [
            ("keep_inventory", 0),
            ("minecraft:advance_time", 1),
            ("random_tick_speed", 3),
            ("keep_inventory true", 1),
            ("advance_time false", 0),
            ("disableRaids true", 1),
            ("raids", 0),
            ("random_tick_speed 0", 0),
            ("fire_spread_radius_around_player -1", -1),
            ("minecraft:random_tick_speed 42", 42),
        ] {
            let reply = server.run(0, PermissionLevel::Owners, &format!("{store} {args}"));
            assert!(reply.errors.is_empty(), "{args}: {reply:?}");
            assert_eq!(server.board().score("#r", "c").map(|s| s.value), Some(result), "{args}");
            assert_eq!(server.board().score("#ok", "c").map(|s| s.value), Some(1), "{args}");
        }
        for (args, error) in [
            ("minecraft:random_tick_speed 42", "Game rule random_tick_speed is already set to 42"),
            ("random_tick_speed -1", "random_tick_speed must be 0..2147483647"),
        ] {
            let reply = server.run(0, PermissionLevel::Owners, &format!("{store} {args}"));
            assert_eq!(reply.errors, [error]);
            assert_eq!(server.board().score("#r", "c").unwrap().value, 0);
            assert_eq!(server.board().score("#ok", "c").unwrap().value, 0);
        }
        let source = server.mod_source(None, SPAWN);
        let ran = server.run_for_mod(&source, "/gamerule random_tick_speed", u64::MAX);
        assert!(ran.errors.is_empty());
        assert_eq!(ran.result, 42);
    });
    g.outputs.clear();
    assert_eq!(
        g.ok("execute store result storage test rule int 1 run function test:rule"),
        "Running function test:rule\nFunction test:rule returned 17"
    );
    assert!(!g.outputs.iter().any(|o| matches!(o, Output::World(..))), "the function body is silent");
    assert_eq!(g.ok("data get storage test rule"), "Storage minecraft:test has the following contents: 17");
}

#[test]
fn execute_suggests_function_conditions_and_their_loaded_names() {
    use voxelcraft::commands::{Known, complete_with, suggestions_with};

    let known =
        Known { functions: vec!["test:yes".into()], function_tags: vec!["test:sums".into()], ..Known::default() };
    for prefix in ["/execute if ", "/execute unless "] {
        let (at, words) = suggestions_with(prefix, &[], &known, PermissionLevel::Gamemasters, false).unwrap();
        assert_eq!(at, prefix.len());
        assert!(words.iter().any(|word| word == "function"), "{prefix}{words:?}");
        assert!(suggestions_with(prefix, &[], &known, PermissionLevel::All, false).is_none());
        for (typed, full) in [
            ("fu", "function"),
            ("function", "function "),
            ("function test:y", "function test:yes"),
            ("function #t", "function #test:sums"),
        ] {
            assert_eq!(complete_with(&format!("{prefix}{typed}"), &[], &known), Some(format!("{prefix}{full}")));
        }
    }
}

#[test]
fn return_values_reach_execute_store() {
    let mut g = Game::new();
    assert_eq!(
        g.ok("execute store result storage test v int 1 run function test:five"),
        "Running function test:five\nFunction test:five returned 5"
    );
    assert_eq!(g.ok("data get storage test v"), "Storage minecraft:test has the following contents: 5");
    // `return fail`: a failure, which stores 0 and reports 0.
    g.ok("execute store success storage test s int 1 run function test:fails");
    assert_eq!(g.ok("data get storage test s"), "Storage minecraft:test has the following contents: 0");
    assert_eq!(g.ok("function test:fails"), "Running function test:fails\nFunction test:fails returned 0");
    // A function that never returns gives no result: nothing is stored.
    assert_eq!(g.ok("execute store result storage test w int 1 run function test:none"), "Running function test:none");
    assert_eq!(g.err("data get storage test w"), "Found no elements matching w");
    // `return` ends the function.
    g.said();
    assert_eq!(g.ok("function test:early"), "Running function test:early\nFunction test:early returned 1");
    assert!(g.said().is_empty());
    // `return run`: the called function's or the command's result.
    assert_eq!(g.ok("function test:rr"), "Running function test:rr\nFunction test:rr returned 5");
    assert_eq!(g.said(), ["[Ada] before"]);
    assert_eq!(g.ok("function test:rr_data"), "Running function test:rr_data\nFunction test:rr_data returned 5");
    // A command that fails makes the function fail.
    assert_eq!(g.ok("function test:rr_fail"), "Running function test:rr_fail\nFunction test:rr_fail returned 0");
    // A tag's results add up.
    g.ok("execute store result storage test t int 1 run function #test:sums");
    assert_eq!(g.ok("data get storage test t"), "Storage minecraft:test has the following contents: 6");
}

#[test]
fn recursion_stops_at_the_chain_length() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add c dummy");
    // Each round is a call and a command.
    g.rules.set("max_command_sequence_length", "100").unwrap();
    g.ok("function test:loop");
    assert_eq!(g.score("#n"), "#n has 50 [c]");
    // Deep recursion runs from the queue, not the stack.
    g.rules.set("max_command_sequence_length", "65536").unwrap();
    g.ok("scoreboard players set #n c 0");
    g.ok("function test:loop");
    assert_eq!(g.score("#n"), "#n has 32768 [c]");
}

/// `return run function` nests each call's frame in the last one's, so the
/// chain's results and teardown walk 15,000 frames without the stack.
#[test]
fn deep_return_run_chains_return_and_drop() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add c dummy");
    g.ok("function test:deep");
    assert_eq!(g.score("#d"), "#d has 15000 [c]");
}

/// Nested `execute … run` and `return run` stop at a depth the parser's
/// stack can take, with an error rather than a crash.
#[test]
fn commands_nested_too_deeply_are_refused() {
    let mut g = Game::new();
    let line = format!("{}say hi", "execute run ".repeat(100));
    assert!(g.err(&line).contains("Command nested too deeply"), "{}", g.err(&line));
    let line = format!("{}say hi", "execute run ".repeat(60));
    g.ok(&line);
}

#[test]
fn macros_take_compounds_and_data() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add c dummy");
    g.ok(r#"function test:greet {name:"Bo",n:3}"#);
    assert_eq!(g.said(), ["[Ada] hello Bo"]);
    assert_eq!(g.score("#m"), "#m has 3 [c]");
    assert_eq!(
        g.err("function test:greet"),
        "Failed to instantiate function test:greet: Missing arguments to function test:greet"
    );
    assert_eq!(
        g.err("function test:greet {name:x}"),
        "Failed to instantiate function test:greet: Missing argument n to function test:greet"
    );
    g.ok(r#"data merge storage args {who:{name:"Cy",n:4},n:1}"#);
    g.ok("function test:greet with storage args who");
    assert_eq!(g.said(), ["[Ada] hello Cy"]);
    assert_eq!(g.score("#m"), "#m has 4 [c]");
    assert!(g.err("function test:greet with storage args n").starts_with("Invalid argument type: "));
    assert_eq!(
        g.err("function test:greet with storage args"),
        "Failed to instantiate function test:greet: Missing argument name to function test:greet"
    );
    // The game never runs a macro without arguments.
    assert!(g.server(|s| s.run_function_id("test:greet", SPAWN)));
    assert!(g.said().is_empty());
}

#[test]
fn schedule_replaces_appends_clears_and_saves() {
    let mut g = Game::new();
    g.world.maps.game_ticks = 100;
    assert_eq!(
        g.ok("schedule function test:hello 10"),
        "Scheduled function 'test:hello' in 10 tick(s) at gametime 110"
    );
    assert_eq!(
        g.ok("schedule function test:hello 1s"),
        "Scheduled function 'test:hello' in 20 tick(s) at gametime 120"
    );
    assert_eq!(g.functions.schedule.events().len(), 1, "replace is the default");
    g.ok("schedule function test:hello 5 append");
    g.ok("schedule function #test:all 5 append");
    assert_eq!(g.ok("schedule function #test:all 7"), "Scheduled tag 'test:all' in 7 tick(s) at gametime 107");
    let ids: Vec<(String, i64)> =
        g.functions.schedule.events().iter().map(|e| (e.id.clone(), e.trigger_time)).collect();
    let expected = [("test:hello", 105), ("#test:all", 107), ("test:hello", 120)].map(|(id, t)| (id.to_string(), t));
    assert_eq!(ids, expected);
    assert_eq!(g.err("schedule function test:hello 0"), "Can't schedule for current tick");
    assert_eq!(g.err("schedule function test:missing 0"), "Unknown function test:missing");
    assert_eq!(g.err("schedule function test:greet 5"), "Can't schedule a macro");

    // Saved with the world, and read back in order.
    let saved = Schedule::deserialize(&g.functions.schedule.serialize());
    let back: Vec<(String, i64)> = saved.events().iter().map(|e| (e.id.clone(), e.trigger_time)).collect();
    assert_eq!(back, ids);
    g.functions = Functions::new(library(), saved);

    // Each event runs at its game time, as the server.
    for now in 101..=120 {
        g.world.maps.game_ticks = now;
        g.server(|s| s.run_scheduled(now as i64, SPAWN));
        match now {
            105 => assert_eq!(g.said(), ["[Server] hi"]),
            107 => assert_eq!(g.said(), ["[Server] hi", "[Server] two"]),
            120 => assert_eq!(g.said(), ["[Server] hi"]),
            _ => assert!(g.said().is_empty(), "{now}"),
        }
    }
    assert!(g.functions.schedule.is_empty());

    g.ok("schedule function test:hello 5");
    g.ok("schedule function test:hello 6 append");
    assert_eq!(g.ok("schedule clear test:hello"), "Removed 2 schedule(s) with ID test:hello");
    assert_eq!(g.err("schedule clear test:hello"), "No schedules with ID test:hello");
    // A tag's events are cleared by the name scheduling gave them.
    g.ok("schedule function #test:all 5");
    assert_eq!(g.ok("schedule clear #test:all"), "Removed 1 schedule(s) with ID #test:all");
    assert!(g.functions.schedule.is_empty());
}

#[test]
fn load_runs_once_then_tick_every_tick() {
    let mut g = Game::new();
    g.server(|s| s.tick_functions(SPAWN));
    assert_eq!(g.said(), ["[Server] load", "[Server] tick"]);
    g.server(|s| s.tick_functions(SPAWN));
    assert_eq!(g.said(), ["[Server] tick"]);
    // `/reload` runs the load tag again.
    g.functions.replace_library(library());
    g.server(|s| s.tick_functions(SPAWN));
    assert_eq!(g.said(), ["[Server] load", "[Server] tick"]);
}

#[test]
fn execute_if_function_tests_the_result() {
    let mut g = Game::new();
    g.ok("execute if function test:yes run say yes");
    g.ok("execute if function test:no run say no");
    g.ok("execute unless function test:no run say unless");
    g.ok("execute if function test:none run say none");
    g.ok("execute if function #test:sums run say sums");
    // The tested function runs (as the source); one with no `/return`
    // fails the test.
    assert_eq!(g.said(), ["[Ada] yes", "[Ada] unless", "[Ada] nothing returned", "[Ada] sums"]);
    // The test must lead somewhere.
    let reply = g.run_as(PermissionLevel::Owners, "execute if function test:yes");
    assert!(reply.errors.join("\n").contains("<--[HERE]"), "{reply:?}");
    assert!(g.said().is_empty());
}

#[test]
fn execute_on_follows_relations() {
    let mut g = Game::new();
    g.entities.spawn(MobKind::Chicken, FEET + DVec3::X * 2.0);
    g.entities.spawn(MobKind::Zombie, FEET + DVec3::X * 2.0);
    let (chicken, zombie) = (0, 1);
    g.entities.mobs[chicken].uid = 900;
    g.entities.mobs[zombie].uid = 901;
    g.entities.mobs[zombie].riding = Some(MOB_VEHICLE | 900);
    g.entities.mobs[chicken].leash = Some(Leash::Player(PlayerId::HOST));
    for line in [
        "execute as @e[type=zombie] on vehicle if entity @s[type=chicken]",
        "execute as @e[type=chicken] on passengers if entity @s[type=zombie]",
        "execute as @e[type=chicken] on controller if entity @s[type=zombie]",
    ] {
        assert!(g.ok(line).starts_with("Test passed"), "{line}");
    }
    g.ok("execute as @e[type=chicken] on leasher run say I lead");
    assert_eq!(g.said(), ["[Ada] I lead"]);
    // Nothing to follow: no sources, so nothing runs.
    g.ok("execute as @e[type=chicken] on vehicle run say never");
    g.ok("execute as @e[type=zombie] on owner run say never");
    g.ok("execute on vehicle run say never");
    assert!(g.said().is_empty());
}

#[test]
fn a_function_can_reuse_a_removed_objects_uuid_and_find_its_replacement() {
    let mut g = Game::new();
    g.ok("summon marker ~ ~ ~ {UUID:[I;1,2,3,4]}");
    for _ in 0..2 {
        g.ok("function test:replace");
        assert_eq!(g.entities.displays.len(), 1);
        assert!(g.entities.displays[0].tags.has("replacement"));
        g.ok("tag 00000001-0000-0002-0000-000300000004 remove replacement");
    }
    // A living mob is still present during its death animation.
    g.ok("kill 00000001-0000-0002-0000-000300000004");
    g.ok("summon cow ~ ~ ~ {UUID:[I;1,2,3,4]}");
    g.ok("kill 00000001-0000-0002-0000-000300000004");
    assert!(g.err("summon marker ~ ~ ~ {UUID:[I;1,2,3,4]}").contains("duplicate UUIDs"));
}

#[test]
fn execute_summon_makes_the_source() {
    let mut g = Game::new();
    assert!(g.ok("execute summon minecraft:pig if entity @s[type=pig]").starts_with("Test passed"));
    assert_eq!(g.entities.mobs.iter().filter(|m| m.kind == MobKind::Pig).count(), 1);
    g.ok("execute positioned 8.5 150 12.5 summon cow run tp @s ~ ~ ~1");
    let cow = g.entities.mobs.iter().find(|m| m.kind == MobKind::Cow).expect("a cow");
    assert!((cow.pos.z - 13.5).abs() < 1e-6, "{:?}", cow.pos);
    g.peaceful = true;
    assert_eq!(g.err("execute summon zombie run say x"), "Monsters cannot be summoned in Peaceful difficulty");
    assert_eq!(g.err("execute positioned 0 150 40000000 summon pig run say x"), "Invalid position for summon");
}

#[test]
fn command_blocks_call_functions() {
    let mut g = Game::new();
    let p = SPAWN + IVec3::new(0, 0, -4);
    let place = |g: &mut Game, command: &str| {
        g.world.set_block(p, cb::encode(State { kind: Kind::Impulse, facing: 5, conditional: false }));
        g.world.command_block_mut(p).unwrap().base.set_command(command);
        g.world.set_block(p - IVec3::X, Block::AIR);
        g.world.set_block(p - IVec3::X, r::REDSTONE_BLOCK);
        g.world.tick_redstone();
        g.server(|s| s.run_command_blocks(0));
    };
    place(&mut g, "function test:hello");
    assert_eq!(g.said(), ["[@] hi"]);
    // A function that doesn't return never calls back: no success.
    assert_eq!(g.world.command_block(p).unwrap().base.success_count, 0);
    place(&mut g, "function test:five");
    let base = &g.world.command_block(p).unwrap().base;
    assert_eq!(base.success_count, 1);
    assert_eq!(base.last_output.as_deref(), Some("[00:00:00] Function test:five returned 5"));
    let told = g.outputs.iter().filter_map(Output::chat).map(|(_, line)| line).collect::<Vec<_>>();
    assert_eq!(told, ["[@: Running function test:five]", "[@: Function test:five returned 5]"]);
    g.outputs.clear();
    place(&mut g, "function test:mute");
    let base = &g.world.command_block(p).unwrap().base;
    assert_eq!(base.success_count, 1);
    assert_eq!(base.last_output.as_deref(), Some("[00:00:00] Running function test:mute"));
    let told = g.outputs.iter().filter_map(Output::chat).map(|(_, line)| line).collect::<Vec<_>>();
    assert_eq!(told, ["[@: Running function test:mute]"]);
    // Disabling the block's broadcasts still lets it track its own output.
    g.outputs.clear();
    g.rules.set("send_command_feedback", "true").unwrap();
    g.rules.set("command_block_output", "false").unwrap();
    place(&mut g, "function test:five");
    assert_eq!(
        g.world.command_block(p).unwrap().base.last_output.as_deref(),
        Some("[00:00:00] Function test:five returned 5")
    );
    assert!(!g.outputs.iter().any(|o| o.chat().is_some()));
    // Its own `/execute` branches count, not the function's.
    place(&mut g, "execute as @a run function test:hello");
    assert_eq!(g.said(), ["[Ada] hi"]);
    assert_eq!(g.world.command_block(p).unwrap().base.success_count, 0);
}
