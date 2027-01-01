//! v1.16 Track 0: land that `/forceload` keeps loaded answers every command,
//! whenever it comes: before a server's first tick, between any two, with
//! nobody on it, paused, frozen or sprinting, and as soon as the world is
//! open again. Java loads the land before `/forceload` returns
//! (`ServerLevel.setChunkForced`) and before the first tick after a start
//! (`MinecraftServer.prepareLevels`).

use std::sync::Arc;

use super::*;
use crate::app::App;
use crate::app::mods::tests::Folder;
use crate::world::terrain::Dimension;
use glam::IVec3;
use voxelcraft::commands::function::{FunctionLibrary, Functions, Schedule};
use voxelcraft::mods::Installed;

const LEVELS: [&str; 2] = ["minecraft:overworld", "minecraft:the_nether"];
const CHANGED: &str = "Changed the block";
const PASSED: &str = "Test passed";

/// Runs a line on the console, which must answer `reply`.
#[track_caller]
fn says(game: &mut Game, line: &str, reply: &str) {
    let said: Vec<String> = game.run_console_command(line).iter().map(Text::to_string).collect();
    assert!(said.len() == 1 && said[0].starts_with(reply), "{line}: {said:?}");
}

/// Marks chunk `x`, 1000 (in blocks) in two levels and uses the land it
/// holds, two chunks from the mark, before the game does anything else.
#[track_caller]
fn uses_new_land(game: &mut Game, x: i32) {
    for level in LEVELS {
        let on = format!("execute in {level} run");
        says(game, &format!("{on} forceload add {x} 1000"), "Marked chunk");
        says(game, &format!("{on} setblock {} 100 1000 gold_block", x + 32), CHANGED);
        let marker = format!("summon marker {x} 100 1000 {{Tags:[\"at{x}\"]}}");
        says(game, &format!("{on} {marker}"), "Summoned new");
    }
    finds_land(game, x);
}

/// What [`uses_new_land`] put there is there.
#[track_caller]
fn finds_land(game: &mut Game, x: i32) {
    for level in LEVELS {
        says(game, &format!("execute in {level} if block {} 100 1000 gold_block", x + 32), PASSED);
    }
    says(game, &format!("execute if entity @e[tag=at{x}]"), "Test passed. Count: 2");
}

/// How many storage columns that tickets hold aren't in, in every level.
fn missing(game: &Game) -> usize {
    let levels = std::iter::once(&game.world).chain(game.levels.iter().map(|l| &l.world));
    levels.map(|world| world.kept_columns_missing().len()).sum()
}

/// Steps the server until all that tickets hold is in. These steps come
/// faster than 20 a second, so it mustn't count its empty ones and pause.
#[track_caller]
fn streams(game: &mut Game) {
    game.server.as_mut().unwrap().config.pause_when_empty_seconds = 0;
    let deadline = Instant::now() + Duration::from_secs(60);
    while missing(game) > 0 {
        let (left, jobs) = (missing(game), game.world.pending_jobs());
        assert!(Instant::now() < deadline, "{left} columns still to stream in, {jobs} jobs under way");
        game.server_step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// `control_the_machines_without_mods` (tests/mod_meetings.rs) with a tick
/// after each line. Where the server read its first lines just before its
/// first tick, as on a slow machine, that tick dropped the land they had
/// marked, and the next lines were refused until it was back.
#[test]
fn a_mark_from_before_the_first_tick_holds_through_it() {
    let (mut game, dir) = open_test_server("kept-first-tick");
    says(&mut game, "forceload add 0 0 31 15", "Marked 2 chunks");
    // Tickets at chunks 0 and 1, 0 reach chunks -2 to 3 and -2 to 2.
    for i in 0..40 {
        let (x, z) = (-32 + i * 95 / 39, 47 - i * 79 / 39);
        says(&mut game, &format!("setblock {x} 200 {z} stone"), CHANGED);
        game.server_step();
        says(&mut game, &format!("execute if block {x} 200 {z} stone"), PASSED);
    }
    assert!(game.world.maps.game_ticks >= 40, "it ticked");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// `pause-when-empty-seconds`: a paused server ticks no level and streams
/// nothing, but still runs its console's lines.
#[test]
fn a_paused_server_uses_the_land_it_marks() {
    let (mut game, dir) = open_test_server("kept-paused");
    game.server.as_mut().unwrap().config.pause_when_empty_seconds = 1;
    for _ in 0..30 {
        game.server_step();
    }
    let time = game.world.maps.game_ticks;
    uses_new_land(&mut game, 1000);
    for _ in 0..3 {
        game.server_step();
        finds_land(&mut game, 1000);
    }
    assert_eq!(game.world.maps.game_ticks, time, "it was paused all along");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_frozen_server_uses_the_land_it_marks() {
    let (mut game, dir) = open_test_server("kept-frozen");
    game.server_step();
    says(&mut game, "tick freeze", "The game is frozen");
    let time = game.world.maps.game_ticks;
    uses_new_land(&mut game, 1000);
    says(&mut game, "forceload add 5008 1008 5263 1263", "Marked 256 chunks");
    game.server_step();
    finds_land(&mut game, 1000);
    streams(&mut game);
    finds_land(&mut game, 1000);
    assert_eq!(game.world.maps.game_ticks, time, "it was frozen all along");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// A sprint leaves the server no idle moment, and its main level streams
/// all the same, as its others do.
#[test]
fn a_sprinting_server_loads_what_it_keeps() {
    let (mut game, dir) = open_test_server("kept-sprint");
    game.server_step();
    says(&mut game, "tick sprint 100d", "The game is sprinting");
    uses_new_land(&mut game, 1000);
    // The most one command marks is more than it loads.
    says(&mut game, "forceload add 5008 1008 5263 1263", "Marked 256 chunks");
    assert!(missing(&game) > 0, "what lies round the marks is still to come");
    streams(&mut game);
    assert!(game.tick_rate.sprinting(), "the land came in during the sprint");
    finds_land(&mut game, 1000);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// `prepareLevels`: what the saved tickets hold is in before the first
/// tick, in every level: `/forceload`'s land and a portal's, with the
/// blocks and the entities there.
#[test]
fn a_restarted_server_opens_with_its_kept_land() {
    let (mut game, dir) = open_test_server("kept-restart");
    uses_new_land(&mut game, 1000);
    game.place_portal_ticket(IVec3::new(-1000, 64, 1000));
    assert!(game.stop_server());
    drop(game);

    let mut game = start_test_server(&dir);
    assert_eq!(missing(&game), 0);
    assert!(game.world.column_loaded(-1000, 1000), "a portal's land");
    let i = game.level_index(Dimension::Nether).unwrap();
    for world in [&game.world, &game.levels[i].world] {
        assert!(world.column_loaded(960, 960) && world.column_loaded(1039, 1039), "the whole ring");
    }
    finds_land(&mut game, 1000);
    for _ in 0..3 {
        game.server_step();
        finds_land(&mut game, 1000);
    }
    says(&mut game, "forceload remove all", "Unmarked all");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// A command block on a clock that compares two places far apart: Java
/// gives what lies between them a new one-tick ticket with each read. Here
/// that land was dropped and made again on this thread every other tick, and
/// every tick in a level nobody is in.
#[test]
fn land_a_command_reads_every_tick_isnt_made_again_each_time() {
    let (mut game, dir) = open_test_server("kept-clock");
    for level in LEVELS {
        for x in [1000, 1200] {
            says(&mut game, &format!("execute in {level} run forceload add {x} 1000"), "Marked chunk");
        }
    }
    let between = |game: &Game| {
        let worlds = std::iter::once(&game.world).chain(game.levels.iter().map(|l| &l.world));
        worlds.filter(|world| world.column_loaded(1100, 1000)).count()
    };
    assert_eq!(between(&game), 0);
    for tick in 0..8 {
        for level in LEVELS {
            let compare = "if blocks 1000 200 1000 1200 200 1000 1000 210 1000 all";
            says(&mut game, &format!("execute in {level} {compare}"), PASSED);
        }
        game.server_step();
        assert_eq!(between(&game), 2, "after tick {tick}");
    }
    // Reading one block there is a read like any other.
    for tick in 0..8 {
        for level in LEVELS {
            says(&mut game, &format!("execute in {level} if block 1100 200 1000 air"), PASSED);
        }
        game.server_step();
        assert_eq!(between(&game), 2, "after tick {tick} of reading one block");
    }
    for _ in 0..3 {
        game.server_step();
    }
    assert_eq!(between(&game), 0, "nothing reads it any more");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Land that is marked, unmarked and used again while its chunks are being
/// written, and while a worker still reads them: what was built there and
/// who stands there are there once.
#[test]
fn land_that_comes_and_goes_keeps_one_of_everything() {
    let (mut game, dir) = open_test_server("kept-again");
    says(&mut game, "forceload add 1000 1000", "Marked chunk");
    says(&mut game, "setblock 1032 100 1000 chest{Items:[{Slot:0b,id:\"stone\",count:3}]}", CHANGED);
    says(&mut game, "summon pig 1030 100 1000 {NoAI:1b,NoGravity:1b,Tags:[\"one\"]}", "Summoned new");
    for i in 0..24 {
        for _ in 0..i % 3 {
            game.server_step();
        }
        says(&mut game, "forceload remove 1000 1000", "Unmarked chunk");
        // A step later the land goes and its records are queued.
        for _ in 0..1 + i % 4 {
            game.server_step();
        }
        if i % 2 == 0 {
            says(&mut game, "forceload add 1000 1000", "Marked chunk");
        } else {
            // Streaming has begun when the first command comes.
            game.world.force_chunks([(62, 62)]);
            game.server_step();
        }
        if i % 4 == 3 {
            // Several columns, which the workers load together.
            let compare = "execute if blocks 1000 90 1000 1039 90 1039 1000 90 1000 all";
            says(&mut game, compare, PASSED);
        }
        // A selector loads nothing, but this does, and the pig stands beside it.
        says(&mut game, "execute if data block 1032 100 1000 Items[{count:3}]", "Test passed");
        says(&mut game, "execute if entity @e[type=pig,tag=one]", "Test passed. Count: 1");
    }
    streams(&mut game);
    says(&mut game, "execute if entity @e[type=pig,tag=one]", "Test passed. Count: 1");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// The most one command marks, in every level: each corner can be built on
/// at once, a server stopped while the rest still streams in keeps all of
/// it, and the next start has it in.
#[test]
fn every_level_keeps_the_most_chunks_one_command_marks() {
    const LEVELS: [&str; 3] = ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"];
    let (mut game, dir) = open_test_server("kept-most");
    // Chunks 313 to 328 each way, and two more.
    let corners = [(4976, 976), (5295, 976), (4976, 1295), (5295, 1295)];
    for level in LEVELS {
        says(&mut game, &format!("execute in {level} run forceload add 5008 1008 5263 1263"), "Marked 256 chunks");
        for (x, z) in corners {
            says(&mut game, &format!("execute in {level} run setblock {x} 100 {z} gold_block"), CHANGED);
        }
    }
    game.server_step();
    assert!(missing(&game) > 0, "stopped while it streams in");
    assert!(game.stop_server());
    drop(game);

    let mut game = start_test_server(&dir);
    assert_eq!(missing(&game), 0);
    for level in LEVELS {
        for (x, z) in corners {
            says(&mut game, &format!("execute in {level} if block {x} 100 {z} gold_block"), PASSED);
        }
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Flips bytes in every record of the region files below `dir`.
fn damage_records(dir: &std::path::Path) -> usize {
    let mut damaged = 0;
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            damaged += damage_records(&path);
        } else if path.extension().is_some_and(|e| e == "vxr") {
            let mut bytes = std::fs::read(&path).unwrap();
            let sector = voxelcraft::world::region::SECTOR as usize;
            // After the magic sector, the table says where each record starts.
            for at in (sector..9 * sector).step_by(8) {
                let start = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize * sector;
                if start > 0 {
                    bytes[start + 40] ^= 0xff;
                    damaged += 1;
                }
            }
            std::fs::write(&path, bytes).unwrap();
        }
    }
    damaged
}

/// Kept land whose saved chunks don't read is made anew, as land that
/// streams in is, and the start waits for it no longer than for any other.
#[test]
fn a_server_opens_with_damaged_chunks_under_a_mark() {
    let (mut game, dir) = open_test_server("kept-damaged");
    uses_new_land(&mut game, 1000);
    assert!(game.stop_server());
    drop(game);
    assert!(damage_records(&dir) > 0);

    let mut game = start_test_server(&dir);
    assert_eq!(missing(&game), 0);
    for level in LEVELS {
        says(&mut game, &format!("execute in {level} if block 1032 100 1000 gold_block"), "Test failed");
    }
    uses_new_land_again(&mut game);
    assert!(game.stop_server());
    drop(game);
    let mut game = start_test_server(&dir);
    for level in LEVELS {
        says(&mut game, &format!("execute in {level} if block 1032 100 1000 gold_block"), PASSED);
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// The blocks of [`uses_new_land`], where the land is marked already.
#[track_caller]
fn uses_new_land_again(game: &mut Game) {
    for level in LEVELS {
        says(game, &format!("execute in {level} run setblock 1032 100 1000 gold_block"), CHANGED);
    }
}

/// Each line of a function sees the land an earlier one marked, and what a
/// later tick's function finds there is what the first one built.
#[test]
fn a_function_builds_on_the_land_it_marks() {
    let (mut game, dir) = open_test_server("kept-function");
    let build = r#"forceload add 1000 1000
        setblock 1000 200 1000 chest{Items:[{Slot:0b,id:"stone",count:3}]}
        data modify storage t:kept items set from block 1000 200 1000 Items
        fill 1000 200 1010 1030 200 1010 gold_block
        clone 1000 200 1010 1030 200 1010 970 200 1012
        execute if data storage t:kept items[0] if block 970 200 1012 gold_block run function t:note
        schedule function t:check 2t"#;
    let note = "item replace block 1000 200 1000 container.5 with diamond 7";
    let check = r#"execute if data block 1000 200 1000 Items[{id:"minecraft:diamond",count:7}] if block 1030 200 1010 gold_block run setblock 960 200 1000 emerald_block"#;
    let files = [("t:build", build), ("t:note", note), ("t:check", check)];
    let files = files.map(|(id, text)| (id.to_string(), text.as_bytes().to_vec())).to_vec();
    let library = FunctionLibrary::from_files(files, Vec::new());
    assert_eq!(library.errors, Vec::<String>::new());
    game.functions = Functions::new(library, Schedule::default());
    game.server_step();
    game.run_console_command("function t:build");
    for _ in 0..4 {
        game.server_step();
    }
    says(&mut game, "execute if block 960 200 1000 emerald_block", PASSED);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// An operator whose client has none of the land, in another level than
/// most commands go to, and a CLI agent.
#[test]
fn a_guest_and_an_agent_use_land_they_mark_far_from_them() {
    let (mut game, dir) = open_test_server("kept-guests");
    game.agents.insert("Alex".into(), voxelcraft::agent::Agent::new(game.session.player.pos));
    game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
    let mut alex = join_alex(&mut game);
    game.run_console_command("op Alex");
    for (line, reply) in [
        ("/forceload add 1000 1000", "Marked chunk [62, 62] in minecraft:the_nether"),
        ("/setblock 1032 100 1000 gold_block", CHANGED),
        ("/execute if block 1032 100 1000 gold_block", PASSED),
        ("/execute in overworld run forceload add 1000 1000", "Marked chunk [62, 62] in minecraft:overworld"),
        ("/execute in overworld run setblock 1032 100 1000 gold_block", CHANGED),
        ("/setblock 3000 100 1000 gold_block", "That position is not loaded"),
    ] {
        guest_reply(&mut game, &mut alex, line, &[reply]);
    }

    game.run_console_command("op Agent");
    (game.allow_commands, game.agents.cheats) = (true, true);
    for (line, ok) in [
        ("forceload add 2000 1000", true),
        ("setblock 2032 100 1000 gold_block", true),
        ("execute if block 2032 100 1000 gold_block", true),
        ("setblock 3000 100 1000 gold_block", false),
    ] {
        let reply = cli_request(&mut game, line);
        assert_eq!(reply["ok"], ok, "{line}: {reply}");
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// The window's game, whose host and second player type the commands: the
/// land is there at once, and again when the world is opened, before its
/// first frame.
#[test]
fn a_world_opens_in_the_window_with_its_kept_land() {
    let f = Folder::new("kept-window");
    // `App::play_with_packs`, without the settings a renderer wants.
    let open = |wait: u64| {
        let args = ["--screenshot", "unused.png", "--seed", "42"];
        let args = crate::parse_args_from(args.map(String::from)).unwrap();
        let mut app = App::new(args, f.0.clone());
        let mods = Arc::new(Installed::none());
        let (data, lock) = app.prepare_world("world", None, false, false, &mods).unwrap();
        let mut game = Game::start(f.shell(mods, true), &app.args, &f.0, "world", None, data);
        game.session_lock = lock;
        game.open_kept_land(Duration::from_secs(wait));
        game
    };
    let mut game = open(300);
    assert!(game.has_host());
    game.virtual_pad("none");
    let run = |game: &mut Game, player: Option<&str>, line: &str| {
        let reply = game.run_server_command(player, PermissionLevel::Owners, line);
        assert!(reply.errors.is_empty(), "{line}: {:?}", reply.errors);
        game.apply_command_outputs();
    };
    for (player, x) in [(None, 1000), (Some("Player2"), 2000)] {
        for level in LEVELS {
            let on = format!("execute in {level} run");
            run(&mut game, player, &format!("{on} forceload add {x} 1000"));
            run(&mut game, player, &format!("{on} setblock {} 100 1000 gold_block", x + 32));
            run(&mut game, player, &format!("{on} summon marker {x} 100 1000 {{Tags:[\"kept\"]}}"));
        }
    }
    // More land than is loaded between two looks at the clock.
    run(&mut game, None, "forceload add 4000 4000 4255 4255");
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    // Where the window waits no longer, a command loads what it needs.
    let mut game = open(0);
    assert!(missing(&game) > 0);
    run(&mut game, None, "execute if block 1032 100 1000 gold_block");
    // Where it stops within a level, who was saved with the land that is in
    // is there for the mods' first event.
    game.load_kept_land(|done, _| done == 0);
    assert!(game.world.column_loaded(1000, 1000) && !game.world.kept_columns_missing().is_empty());
    assert!(game.world.take_entity_loads().is_empty(), "no chunk still waits for its entities");
    drop(game);
    let mut game = open(300);
    assert_eq!(missing(&game), 0);
    for (level, x) in LEVELS.into_iter().flat_map(|level| [(level, 1000), (level, 2000)]) {
        run(&mut game, None, &format!("execute in {level} if block {} 100 1000 gold_block", x + 32));
    }
    let found = game.run_server_command(None, PermissionLevel::Owners, "execute if entity @e[tag=kept]");
    assert_eq!(found.feedback, ["Test passed. Count: 4"]);
}
