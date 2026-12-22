//! Security review of v1.13: what a hostile mod can make the game do. An
//! ignored test only prints a measurement, or is run by another.
//! `cargo test --profile ci --locked --lib mods::tests::review -- --ignored --nocapture --test-threads 1`

use std::time::Instant;

use glam::{DVec3, IVec2};

use super::*;
use crate::commands::PlayerRef;
use crate::entity::PlayerId;
use crate::scoreboard::Scoreboard;
use crate::session::PlayerSession;

/// Runs the event it is handed as an operation, as often as the number in
/// `n` says, and gives up before its fuel is gone.
fn repeater(times: u32) -> Vec<u8> {
    let event = format!(
        "(drop (call $read (i32.const 0) (local.get $len)))
         (global.set $n (i32.const 0))
         (loop $l
            (drop (call $call (i32.const 0) (local.get $len)))
            (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const {times}))))"
    );
    module("", &event)
}

fn fuel(mods: &Mods) -> u64 {
    mods.0.as_ref().unwrap().running().unwrap().slots[0].fuel
}

/// Runs `request` `times` times in one event of a mod in a level with
/// `entities` dropped items: milliseconds, and fuel in millions.
fn cost(name: &str, request: Value, times: u32, entities: usize, players: usize) -> (f64, f64) {
    let f = Folder::new(name);
    f.code("repeat", &repeater(times));
    let mods = f.start();
    let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        world.load_test_column(IVec2::new(x, z), 60);
    }
    let mut all = Entities::new(7);
    let stone = crate::inventory::Stack::new(crate::item::Item::from_name("stone").unwrap(), 1);
    for i in 0..entities {
        all.scatter(stone, DVec3::new((i % 64) as f64 - 32.0, 61.0, (i / 64) as f64 % 64.0 - 32.0));
    }
    let mut sessions: Vec<PlayerSession> =
        (0..players).map(|i| PlayerSession::new(PlayerId(i as u32), DVec3::new(8.5, 61.0, 8.5))).collect();
    let refs = sessions.iter_mut().enumerate();
    let refs = refs.map(|(i, session)| PlayerRef { name: format!("Player{i}"), selected: 0, session }).collect();
    let rules = GameRules::default();
    let mut board = Scoreboard::default();
    board.add_objective("x", crate::scoreboard::Criterion::Dummy, "x");
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut all };
    let mut server = Server::new(refs, Dimension::Overworld, vec![level], &rules, 7);
    server.scoreboard = Some(&mut board);
    let mut view = View::default();
    let before = fuel(&mods);
    let start = Instant::now();
    let lent = Access { server: &mut server, view: &mut view };
    mods.call("repeat", Event::Message, request.clone(), Some(lent)).unwrap();
    let millis = start.elapsed().as_secs_f64() * 1000.0;
    let used = (before - fuel(&mods)) as f64 / 1e6;
    let shown: String = request.to_string().chars().take(90).collect();
    println!("{millis:9.1} ms, {used:6.2} M fuel, {:8.2} ms a million: {times} x {shown}", millis / used);
    (millis, used)
}

const NOBODY: &str = "12345678-1234-4234-8234-123456789abc";

/// Looking an entity up by UUID goes through every one there is, and an
/// operation that does pays for that, whoever finds it.
#[test]
fn looking_for_an_entity_is_paid_for_everywhere() {
    let run = |line: &str| json!({"op": "command.run", "command": line});
    let requests = [
        json!({"op": "entity.get", "entity": NOBODY}),
        json!({"op": "command.run", "command": "x", "as": NOBODY}),
        json!({"op": "effect.sound", "sound": "ui.button.click", "entity": NOBODY}),
        json!({"op": "score.get", "holder": NOBODY, "objective": "x"}),
        json!({"op": "score.set", "holder": NOBODY, "objective": "x", "value": 1}),
        run(&format!("kill {NOBODY}")),
        run(&format!("execute as {NOBODY} run seed")),
        run(&format!("execute as {NOBODY} at {NOBODY} if entity {NOBODY} run seed")),
        run(&format!("damage {NOBODY} 1")),
        json!({"op": "player.message", "all": true, "text": {"selector": NOBODY}}),
    ];
    for (i, request) in requests.into_iter().enumerate() {
        let used = |entities| cost(&format!("look-{i}-{entities}"), request.clone(), 5, entities, 1).1 * 1e6 / 5.0;
        let each = ((used(3_000) - used(0)) / 3_000.0).round();
        assert!(each >= limits::LOOK_FUEL as f64, "{request}: {each} fuel for each entity");
    }
}

/// A lore line may choose entities, and the item's functions only read the
/// game: that is paid for as well.
#[test]
fn entities_an_item_names_are_paid_for() {
    let lore = vec![r#"{selector:"@e[type=pig]"}"#; 50].join(",");
    let lore = format!(r#"{{type:"set_lore",entity:"this",mode:"append",lore:[{lore}]}}"#);
    let table = format!(r#"{{pools:[{{rolls:1,entries:[{{type:"item",name:"stone",modifier:{lore}}}]}}]}}"#);
    let line = format!("execute as @p run loot spawn 8 70 8 loot {table}");
    let request = json!({"op": "command.run", "command": line});
    let used = |entities| cost(&format!("lore-{entities}"), request.clone(), 1, entities, 1).1 * 1e6;
    let each = (used(2_000) - used(0)) / 2_000.0;
    assert!(each >= 50.0 * limits::COMMAND_WORK_FUEL as f64, "{each} fuel for each entity");
}

/// Each stack that is given is a copy of all its item has.
#[test]
fn stacks_that_are_given_are_paid_for_by_their_size() {
    let long = "n".repeat(2_000);
    let item = json!({"id": "stone", "components": {"minecraft:custom_data": {"a": long}}});
    let player = crate::commands::offline_uuid("Player0");
    let used = |stacks: usize, drop: bool| {
        let give = json!({"op": "player.give", "player": player, "item": item, "count": 64 * stacks, "drop": drop});
        cost(&format!("give-{stacks}-{drop}"), give, 1, 0, 1).1 * 1e6
    };
    let work = crate::commands::run::copy_work(long.len()) * limits::COMMAND_WORK_FUEL;
    let [given, dropped] = [false, true].map(|drop| ((used(80, drop) - used(1, drop)) / 79.0) as u64);
    assert!(given >= work + 500, "{given} fuel for each stack");
    assert!(dropped >= given + limits::DROP_FUEL - 10, "{dropped} fuel for each stack that may be dropped");
}

/// A long line takes time to read.
#[test]
fn the_length_of_a_line_is_paid_for() {
    let used = |n: usize| {
        let line = format!("say {}", "a ".repeat(n));
        cost(&format!("length-{n}"), json!({"op": "command.run", "command": line}), 5, 0, 1).1 * 1e6 / 5.0
    };
    let each = (used(10_000) - used(0)) / 20_000.0;
    assert!(each >= limits::LINE_FUEL as f64, "{each} fuel a byte");
}

/// `/ride` for the lowest of a tower of pigs: milliseconds, and fuel in
/// millions.
fn ride_with(height: usize) -> (f64, f64) {
    use crate::entity::mounts::MOB_VEHICLE;
    let f = Folder::new(&format!("tower-{height}"));
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    world.load_test_column(IVec2::ZERO, 60);
    let mut all = Entities::new(7);
    for _ in 0..height + 2 {
        all.spawn(crate::entity::MobKind::Pig, DVec3::new(8.5, 61.0, 8.5));
    }
    all.ensure_mob_ids();
    for i in 1..=height {
        all.mobs[i].riding = Some(MOB_VEHICLE | all.mobs[i - 1].uid);
    }
    let rules = GameRules::default();
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut all };
    let mut server = Server::new(Vec::new(), Dimension::Overworld, vec![level], &rules, 7);
    let mut id = |i: usize| {
        let mob = crate::commands::Target::Entity(0, crate::entity::targets::Key::Mob(i));
        crate::mods::values::target_uuid(&mut server, mob).unwrap()
    };
    let line = format!("ride {} mount {}", id(0), id(height + 1));
    let mount = json!({"op": "command.run", "command": line});
    let mut view = View::default();
    let (before, start) = (fuel(&mods), Instant::now());
    let answer = op(&mods, mount, Some(Access { server: &mut server, view: &mut view })).unwrap();
    let millis = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(answer["result"], 1, "{answer}");
    let used = (before - fuel(&mods)) as f64 / 1e6;
    println!("a tower of {height}: {millis:.1} ms, {used:.3} M fuel");
    (millis, used)
}

/// `/ride` looks for the riders among all mobs. `entity.ride` has a limit;
/// the command has none, as in Java.
#[test]
fn mounting_a_tower_is_paid_for() {
    let [low, high] = [100, 4_000].map(|height| ride_with(height).1 * 1e6);
    let each = (high - low) / 3_900.0;
    assert!(each >= limits::COMMAND_WORK_FUEL as f64 / 4.0, "{each} fuel for each mob");
}

/// The game's main thread has 1 MiB of stack on Windows, which 5,875 riders
/// on each other once took.
#[test]
fn a_tower_of_all_the_mobs_there_may_be_is_climbed() {
    let ride = || ride_with(limits::ENTITIES - 10);
    std::thread::Builder::new().stack_size(1 << 20).spawn(ride).unwrap().join().unwrap();
}

/// A long command line that fails at its end is read for the bytes alone,
/// and long JSON is kept or not.
#[test]
#[ignore = "a measurement of parsing"]
fn how_long_long_requests_take_to_read() {
    let long = |start: &str, part: &str, end: &str| {
        let n = (32_400 - start.len() - end.len()) / part.len();
        format!("{start}{}{end}", part.repeat(n))
    };
    let lines = [
        long("execute ", "if block ~ ~ ~ #minecraft:logs ", "x"),
        long("execute ", "if block ~ ~ ~ oak_stairs[facing=east] ", "x"),
        long("execute ", "as @e[type=!pig,nbt={a:1}] ", "x"),
        long("execute ", "if items entity @s weapon *[count=1] ", "x"),
        long("execute ", "if items entity @s weapon #minecraft:logs ", "x"),
        long("execute ", "store result score a b ", "x"),
        long("execute ", "if biome ~ ~ ~ #minecraft:is_forest ", "x"),
        long("execute ", "summon pig ", "x"),
        long("", "execute run ", "x"),
        long("", "return run ", "x"),
        format!("data merge storage a:b {{a:[I;{}1]}}", "1,".repeat(16_000)),
        format!("data get storage a:b {}", "a[{}]".repeat(6_000)),
        format!("say {}", "@e ".repeat(10_000)),
        format!("say {}", "é".repeat(16_000)),
    ];
    for (i, line) in lines.iter().enumerate() {
        cost(&format!("line-{i}"), json!({"op": "command.run", "command": line}), 20, 0, 1);
    }
    for (i, one) in [json!({"": 0}), json!([0]), json!(0), json!("")].into_iter().enumerate() {
        // As much as fits in the mod's one page of memory.
        let list = vec![one.clone(); 60_000 / (one.to_string().len() + 1)];
        for times in [1, 40] {
            let set = json!({"op": "storage.set", "key": "k", "value": list});
            cost(&format!("json-{i}-{times}"), set, times, 0, 1);
        }
    }
}

/// Lines with `n` lists or compounds in each other.
fn deep(kind: &str, n: usize) -> String {
    match kind {
        "tellraw" => format!("tellraw @s {}", "[".repeat(n)),
        "item" => format!("give @s stone[custom_data={}", "[".repeat(n)),
        "item-closed" => format!("give @s stone[custom_data={}1{}]", "[".repeat(n), "]".repeat(n)),
        "nbt" => format!("data merge storage a:b {{a:{}", "[".repeat(n)),
        "path" => format!("data get storage a:b a{}", "[{a:".repeat(n)),
        "selector" => format!("say @e[nbt={{a:{}", "[".repeat(n)),
        "predicate" => format!("clear @s *[custom_data~{{a:{}", "[".repeat(n)),
        // Values that are read further once they are whole.
        "text" => format!("tellraw @s {}\"a\"{}", "[".repeat(n), "]".repeat(n)),
        "text-extra" => format!("tellraw @s {}\"a\"{}", "{text:a,extra:".repeat(n), "}".repeat(n)),
        "text-hover" => {
            let hover = "{text:a,hover_event:{action:show_text,value:".repeat(n);
            format!("tellraw @s {hover}\"a\"{}", "}}".repeat(n))
        }
        "condition" => {
            let not = "{type:inverted,term:".repeat(n);
            format!("execute if predicate {not}{{type:killed_by_player}}{} run list", "}".repeat(n))
        }
        "modifier" => {
            let all = "{type:sequence,functions:[".repeat(n);
            format!("item modify entity @s weapon {all}{{type:set_count,count:2}}{}", "]}".repeat(n))
        }
        "loot" => {
            let one_of = "{type:alternatives,children:[".repeat(n);
            format!("loot give @s loot {{pools:[{{rolls:1,entries:[{one_of}{{type:empty}}{}]}}]}}", "]}".repeat(n))
        }
        "number" => {
            let sum = "{type:sum,summands:[".repeat(n);
            format!("item modify entity @s weapon {{type:set_count,count:{sum}1{}}}", "]}".repeat(n))
        }
        "box" => {
            let boxes = "[{slot:0,item:{id:chest,components:{container:".repeat(n);
            format!("give @s chest[container={boxes}[]{}]", "}}}]".repeat(n))
        }
        "riders" => {
            format!("summon pig 8 61 8 {}{{}}{}", "{Passengers:[{id:pig,Passengers:[".repeat(n), "]}]}".repeat(n))
        }
        // A line of a function in a mod's `data/`.
        "function" => format!("tellraw @s {}", "[".repeat(n)),
        // What a host sends a guest, as JSON.
        "lan-dialog" => {
            let item = format!("stone[custom_data={}1{}]", "[".repeat(n), "]".repeat(n));
            let body = json!([{"type": "item", "item": item}]);
            json!({"inline": {"type": "minecraft:notice", "title": "", "body": body}}).to_string()
        }
        _ => unreachable!("{kind}"),
    }
}

/// One line in a mod's `command.run`, on a thread with a stack of its own.
/// Only [`deep_command_lines_dont_end_the_game`] starts it.
#[test]
#[ignore = "review: run by the test below in a process of its own"]
fn child_runs_a_deep_line() {
    let Ok(what) = std::env::var("REVIEW_DEEP") else { return };
    let mut parts = what.split(' ');
    let mut next = || parts.next().unwrap().to_owned();
    let (kind, n, stack) = (next(), next().parse().unwrap(), next().parse().unwrap());
    let line = deep(&kind, n);
    let run = move || {
        if kind == "function" {
            let files = vec![("t:deep".to_owned(), line.into_bytes())];
            let library = crate::commands::function::FunctionLibrary::from_files(files, Vec::new());
            println!("the world opens: {:?}", library.errors);
            return;
        }
        if kind == "lan-dialog" {
            let shown: Value = serde_json::from_str(&line).unwrap();
            let shown = crate::commands::dialog::Shown::from_lan(&shown, &crate::dialog::Registry::builtin());
            println!("the guest shows it: {}", shown.is_some());
            return;
        }
        if READ_FURTHER.contains(&&*kind) {
            let reply = typed(&line);
            let short = |l: &[String]| l.iter().map(|l| l.chars().take(90).collect()).collect::<Vec<String>>();
            println!("reply {:?} {:?}", short(&reply.feedback), short(&reply.errors));
            return;
        }
        cost("deep", json!({"op": "command.run", "command": line}), 1, 0, 1);
    };
    std::thread::Builder::new().stack_size(stack).spawn(run).unwrap().join().unwrap();
}

/// The game's main thread has 8 MiB of stack on Linux and macOS, and 1 MiB on
/// Windows. A mod's line has at most 32,500 bytes, a guest's 1,024, and a
/// dialog from the host 131,072. Too deep a value ended the process.
#[test]
fn deep_command_lines_dont_end_the_game() {
    let survives = |kind: &str, n: usize, stack: usize| {
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["mods::tests::review::child_runs_a_deep_line", "--exact", "--ignored"])
            .env("REVIEW_DEEP", format!("{kind} {n} {stack}"))
            .output()
            .unwrap();
        done.status.success()
    };
    let mut ended = Vec::new();
    for kind in ["tellraw", "item", "item-closed", "nbt", "path", "selector", "predicate", "function", "lan-dialog"] {
        let bytes = match kind {
            "lan-dialog" => crate::lan::MAX_DIALOG_JSON,
            // The longest line there may be has two million.
            "function" => 1_900_000,
            _ => 32_400,
        };
        let most = (bytes - deep(kind, 0).len()) / (deep(kind, 1).len() - deep(kind, 0).len());
        for (name, stack) in [("1 MiB", 1 << 20)] {
            if survives(kind, most, stack) {
                println!("{kind}: {most} deep is fine with {name}");
                continue;
            }
            let (mut good, mut bad) = (0, most);
            while bad - good > 1 + good / 50 {
                let middle = good.midpoint(bad);
                if survives(kind, middle, stack) { good = middle } else { bad = middle }
            }
            println!("{kind}: {bad} deep ends the process with {name}, {} bytes a level", stack / bad);
            ended.push(format!("{kind} with {name}"));
        }
    }
    assert_eq!(ended, Vec::<String>::new());
}

/// Those that are read further once they are whole, as deep as they are
/// taken, which takes more of the stack than reading them did.
const READ_FURTHER: [&str; 9] =
    ["text", "text-extra", "text-hover", "condition", "modifier", "loot", "number", "box", "riders"];

/// What a player with every right reads for a line.
fn typed(line: &str) -> crate::commands::Reply {
    let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        world.load_test_column(IVec2::new(x, z), 60);
    }
    let mut all = Entities::new(7);
    let mut session = PlayerSession::new(PlayerId(0), DVec3::new(8.5, 61.0, 8.5));
    session.inventory.slots[0] = Some(crate::inventory::Stack::new(crate::item::Item::from_name("stone").unwrap(), 1));
    let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut session }];
    let rules = GameRules::default();
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut all };
    let mut server = Server::new(players, Dimension::Overworld, vec![level], &rules, 7);
    server.run(0, crate::agent::PermissionLevel::Gamemasters, line)
}

/// The main thread has 8 MiB everywhere (`build.rs` asks for it on Windows).
/// Half of that is enough, also for a compiler that uses more.
#[test]
fn deep_values_that_are_read_further_dont_end_the_game() {
    let run = |kind: &str, n: usize| {
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["mods::tests::review::child_runs_a_deep_line", "--exact", "--ignored", "--nocapture"])
            .env("REVIEW_DEEP", format!("{kind} {n} {}", 4 << 20))
            .output()
            .unwrap();
        let says = String::from_utf8_lossy(&done.stdout).into_owned();
        (done.status.success(), says.lines().find(|l| l.starts_with("reply")).unwrap_or_default().to_owned())
    };
    let ended: Vec<String> = std::thread::scope(|scope| {
        let kinds = READ_FURTHER.map(|kind| {
            scope.spawn(move || {
                assert!(!typed(&deep(kind, 2)).errors.iter().any(|e| e.contains("parse")), "{kind}");
                // How many levels each repetition has differs, so the deepest
                // that is taken is looked for: it is the last before an error.
                let refused = |says: &str| says.contains("deeply") || says.contains("Expected");
                let (mut good, mut bad) = (1usize, 512);
                while bad - good > 1 {
                    let middle = good.midpoint(bad);
                    if refused(&run(kind, middle).1) { bad = middle } else { good = middle }
                }
                let (fine, says) = run(kind, good);
                println!("{kind}: {good} deep, {fine}: {says}");
                (!fine || good < 30).then(|| format!("{kind} {good}"))
            })
        });
        kinds.into_iter().filter_map(|k| k.join().unwrap()).collect()
    });
    assert_eq!(ended, Vec::<String>::new());
}

/// What the process holds, in MiB.
fn resident() -> f64 {
    let text = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: f64 = text.split(' ').nth(1).unwrap().parse().unwrap();
    pages * 4096.0 / 1024.0 / 1024.0
}

/// What a mod stores and what its timers carry is kept as the text it is
/// counted as. Look at it here: run alone, 4 MiB of `[{"":0},…]` took
/// 548 MiB as a tree.
#[test]
#[ignore = "a measurement of memory"]
fn how_much_memory_stored_json_takes() {
    let f = Folder::new("json-memory");
    f.code("puppet", &puppet());
    let mods = f.start();
    for (name, one) in [("objects", "{\"\":0}"), ("lists", "[0]"), ("numbers", "0")] {
        let list = format!("[{}{one}]", format!("{one},").repeat(1_040_000 / (one.len() + 1)));
        let value: Value = serde_json::from_str(&list).unwrap();
        let before = resident();
        let start = Instant::now();
        mods.refill();
        let had = fuel(&mods);
        let mut kept = 0;
        for i in 0..8 {
            mods.refill();
            let set = json!({"op": "storage.set", "key": format!("k{i}"), "value": value});
            kept += usize::from(op(&mods, set, None).is_ok());
        }
        let used = (had - fuel(&mods)) as f64 / 1e6;
        println!(
            "{name}: {kept} MiB of JSON kept in {:.0} MiB; {:.0} ms for each, {used:.1} M fuel for the last",
            resident() - before,
            start.elapsed().as_secs_f64() * 1000.0 / 8.0
        );
        drop(value);
        for i in 0..8 {
            mods.refill();
            let _ = op(&mods, json!({"op": "storage.delete", "key": format!("k{i}")}), None);
        }
    }
}

/// How long the slowest instructions take for their fuel. `TICK_REFILL`'s
/// comment promises 3 to 10 ms for 10 million.
#[test]
#[ignore = "review: a measurement of fuel"]
fn how_long_slow_instructions_take() {
    let grow = "(if (i32.lt_u (memory.size) (i32.const 4000)) (then (drop (memory.grow (i32.const 4000)))))";
    // Each load's address comes from the one before, all over 128 MiB.
    let chase = format!(
        "{grow} (global.set $n (i32.const 0))
         (loop $l
            (local.set $len (i32.and (i32.add (i32.mul (local.get $len) (i32.const 1664525)) (i32.add (i32.const 1013904223)
                (i32.load (local.get $len)))) (i32.const 0x7ffffc0)))
            (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const 2000000))))"
    );
    let fill = format!("{grow} (memory.fill (i32.const 0) (i32.const 1) (i32.const 260000000))");
    let copy = format!("{grow} (memory.copy (i32.const 0) (i32.const 130000000) (i32.const 130000000))");
    let f = Folder::new("slow-code");
    for (id, code) in [("chase", &chase), ("fill", &fill), ("copy", &copy)] {
        f.add(id, json!({"server": "server.wasm", "memory_mib": 256}));
        f.put(&format!("{id}/server.wasm"), &module("", code));
    }
    let mods = f.start();
    for id in ["chase", "fill", "copy"] {
        let left = || {
            let running = mods.0.as_ref().unwrap().running().unwrap();
            running.slots.iter().find(|s| s.me().id() == id).unwrap().fuel
        };
        for _ in 0..3 {
            mods.refill();
            let (before, start) = (left(), Instant::now());
            mods.call(id, Event::Message, json!({}), None).unwrap();
            let (millis, used) = (start.elapsed().as_secs_f64() * 1000.0, (before - left()) as f64 / 1e6);
            println!("{id}: {millis:.0} ms for {used:.2} M fuel, {:.0} ms for 10 M", millis / used * 10.0);
        }
    }
}
