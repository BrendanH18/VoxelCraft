//! Security review of v1.13: what a hostile mod or guest can do to a real
//! game. An ignored test only prints a measurement, or states what doesn't
//! hold yet. Each of those needs a process of its own, since what is interned counts for all:
//! `cargo test --profile ci --locked --bin voxelcraft mods::tests::review::NAME -- --ignored --nocapture`

#[allow(clippy::duplicate_mod)]
#[path = "../../../../tests/fixtures/mods/commander.rs"]
mod commander;

use std::time::Instant;

use super::*;
use commander::commander;
use voxelcraft::commands::offline_uuid;
use voxelcraft::lan::Connection;

const HERE: &str = "minecraft:overworld";

/// Runs one operation on the whole game, as a delivery between ticks does.
fn run(game: &mut Game, request: Value) -> Result<Value, String> {
    let mods = game.mods.server.clone();
    let mut view = game.mod_view();
    mods.refill();
    let reply = game.with_command_server(None, |server, _| {
        mods.call("puppet", Event::Message, request, Some(Access { server, view: &mut view }))
    });
    game.apply_mod_changes(view);
    game.apply_command_outputs();
    let reply = reply.unwrap()?.unwrap();
    match reply.get("ok") {
        Some(value) => Ok(value.clone()),
        None => Err(reply["error"].as_str().unwrap().to_owned()),
    }
}

#[track_caller]
fn ok(game: &mut Game, request: Value) -> Value {
    let shown: String = request.to_string().chars().take(200).collect();
    run(game, request).unwrap_or_else(|e| panic!("{shown}: {e}"))
}

/// A command of the puppet, which must work.
#[track_caller]
fn command(game: &mut Game, line: &str) -> Value {
    let done = ok(game, json!({"op": "command.run", "command": line}));
    let shown: String = line.chars().take(200).collect();
    assert_eq!(done["errors"], json!([]), "{shown}");
    done
}

/// What `Game::server_step` does for each tick.
fn step_server(game: &mut Game) {
    game.poll_lan();
    let centers = game.agents.chunk_loading_positions(&game.gamerules);
    game.world.set_player_centers(&centers);
    game.world.update_background();
    game.world.update_block_light();
    game.tick();
    game.send_lan_state();
}

/// [`step_server`] and the guests' own side.
fn step(game: &mut Game, guests: &mut [Connection]) {
    step_server(game);
    for guest in guests {
        // Each poll reads 64 packets at most, and a flood has more answers.
        for _ in 0..8 {
            let _ = guest.poll().map(|all| all.iter().for_each(tell_goodbye));
        }
    }
}

fn tell_goodbye(packet: &Packet) {
    if let Packet::Disconnect(why) = packet {
        println!("a guest was sent away: {why}");
    }
}

fn server(name: &str) -> (Folder, Game) {
    let f = Folder::new(name);
    f.add("puppet", &puppet());
    let game = start_test_server(&f.0);
    (f, game)
}

/// What the process holds, in MiB.
fn resident() -> f64 {
    let text = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: f64 = text.split(' ').nth(1).unwrap().parse().unwrap();
    pages * 4096.0 / 1024.0 / 1024.0
}

fn folder_bytes(path: &std::path::Path) -> u64 {
    let Ok(list) = fs::read_dir(path) else { return 0 };
    list.flatten()
        .map(|e| {
            let m = e.metadata().unwrap();
            if m.is_dir() { folder_bytes(&e.path()) } else { m.len() }
        })
        .sum()
}

/// `i32::MIN.abs()` is negative, so the range check lets it through.
#[test]
#[ignore = "review: spawn points 2^31 blocks out"]
fn a_spawn_point_outside_the_world_is_refused() {
    let (f, mut game) = server("review-spawn");
    let mut guests = [join_player(&mut game, "Alex")];
    let id = offline_uuid("Alex");
    let far = json!({"op": "player.spawn_point", "player": id, "pos": [i32::MIN, 100, i32::MIN]});
    let answer = run(&mut game, far);
    println!("spawn point: {answer:?}");
    if answer.is_ok() {
        game.run_console_command("kill Alex");
        step(&mut game, &mut guests);
        guests[0].send(Packet::Command("respawn".into())).unwrap();
        for tick in 0..100 {
            let start = Instant::now();
            step(&mut game, &mut guests);
            let took = start.elapsed().as_secs_f64() * 1000.0;
            if tick % 20 == 0 || took > 200.0 {
                let pos = game.agents.players.get("Alex").map(|b| b.agent.session.player.pos);
                println!("tick {tick}: {took:.0} ms, at {pos:?}");
            }
        }
        println!("saved: {}", game.stop_server());
        drop(game);
        let mut game = start_test_server(&f.0);
        let _alex = join_player(&mut game, "Alex");
        println!("again: {:?}", game.agents.players["Alex"].agent.session.player.pos);
    }
    assert!(answer.is_err());
}

/// Guests who send 64 lines in each of `polls` polls of each tick, to a mod
/// that is asked about each.
fn lives(name: &str, guests: usize, polls: usize) {
    let f = Folder::new(name);
    let init = r#"(drop (call $call (i32.const 0) (i32.const 53)))"#;
    let event = "(global.set $n (i32.const 0))
         (loop $l (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const 8000))))";
    // `module` has no data, so the request is written byte by byte.
    let request = r#"{"op":"events.subscribe","events":["before.chat"]}   "#;
    assert_eq!(request.len(), 53);
    let text: String =
        request.bytes().enumerate().map(|(i, b)| format!("(i32.store8 (i32.const {i}) (i32.const {b}))")).collect();
    f.add("filter", &module(&format!("{text}{init}"), event));
    f.add("recorder", &recorder(json!({"events": ["chat"]}), ""));
    let mut game = start_test_server(&f.0);
    let mut all: Vec<Connection> = (0..guests).map(|i| join_player(&mut game, &format!("Guest{i}"))).collect();
    step(&mut game, &mut all);
    let (mut through, mut told) = (0, vec![0; guests]);
    for tick in 0..60 {
        for _ in 0..polls {
            for guest in &mut all {
                for i in 0..64 {
                    guest.send(Packet::Chat(format!("{i}"))).unwrap();
                }
                guest.flush().unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            game.poll_lan();
        }
        step_server(&mut game);
        for (guest, told) in all.iter_mut().zip(&mut told) {
            // Each poll reads 64 packets at most.
            for packet in (0..8).filter_map(|_| guest.poll().ok()).flatten() {
                if let Packet::Chat(line) | Packet::StyledChat(line) = packet {
                    *told += usize::from(line.contains("too much at once"));
                }
            }
        }
        for id in ["filter", "recorder"] {
            assert!(
                game.mods.server.is_running(id),
                "{guests} guests, {polls} polls a tick: {id} stopped in tick {tick}"
            );
        }
        through += game
            .mods
            .server
            .with_me("recorder", |me| {
                let keys: Vec<String> = me.storage.keys("").map(String::from).collect();
                keys.iter().filter(|k| me.storage.delete(k)).count()
            })
            .unwrap();
        assert!(!game.mods_refuse_chat("Guest0", "a line the game asks about for nobody's guest"));
    }
    let sent = 60 * 64 * guests * polls;
    println!("{through} of {sent} lines went through; the guests were told {told:?} times");
    assert!(through > sent / 20 && through < sent * 9 / 10, "{through} of {sent} lines");
    // Once a second at most.
    assert!(told.iter().all(|n| (1..10).contains(n)), "{told:?}");
    assert_eq!(all.len(), game.online_guests().len());
}

/// Chat has no limit, and a mod that hears `before.chat` pays for each line.
#[test]
fn guests_who_flood_the_chat_dont_stop_a_mod() {
    // About 40,000 fuel a line: what reading the event as JSON and looking
    // for a few words takes. The mod was stopped within ten ticks.
    lives("review-chat", 4, 1);
    // As a desktop host does, which polls in every frame.
    lives("review-chat-frames", 2, 3);
}

/// `/clone` pays for cells and not for what they hold.
#[test]
#[ignore = "review: memory and saves that grow for nearly no fuel"]
fn copies_of_full_blocks_are_paid_for() {
    let (f, mut game) = server("review-clone");
    let mut guests = [join_player(&mut game, "Alex")];
    let spawn = game.world_spawn;
    let (x, y, z) = (spawn.x & !15, 200, spawn.z & !15);
    command(&mut game, &format!("forceload add {} {} {} {}", x - 32, z - 32, x + 47, z + 47));
    for _ in 0..200 {
        step(&mut game, &mut guests);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // A command block with the longest command.
    let long = format!("say {}", "x".repeat(32_000));
    let at = [x, y, z];
    ok(&mut game, json!({"op": "world.set_block", "level": HERE, "pos": at, "block": "command_block"}));
    ok(&mut game, json!({"op": "world.set_block_data", "level": HERE, "pos": at, "data": {"Command": long}}));
    let before = resident();
    let start = Instant::now();
    // 1, 2, 4, ... 16 in a row, then rows, then floors.
    for (dx, dy, dz) in [
        (1, 0, 0),
        (2, 0, 0),
        (4, 0, 0),
        (8, 0, 0),
        (0, 0, 1),
        (0, 0, 2),
        (0, 0, 4),
        (0, 0, 8),
        (0, 1, 0),
        (0, 2, 0),
        (0, 4, 0),
        (0, 8, 0),
    ] {
        let to = match (dx, dy, dz) {
            (n, 0, 0) => (n - 1, 0, 0),
            (0, 0, n) => (15, 0, n - 1),
            (_, n, _) => (15, n - 1, 15),
        };
        let line = format!("clone {x} {y} {z} {} {} {} {} {} {}", x + to.0, y + to.1, z + to.2, x + dx, y + dy, z + dz);
        command(&mut game, &line);
    }
    let grown = resident() - before;
    println!("4,096 command blocks: {grown:.0} MiB more, {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    let start = Instant::now();
    assert!(game.stop_server());
    println!(
        "saved in {:.0} ms: the world takes {} MiB; {:.0} MiB resident",
        start.elapsed().as_secs_f64() * 1000.0,
        folder_bytes(&f.0.join("world")) >> 20,
        resident()
    );
    assert!(grown < 32.0, "12 commands made the game {grown:.0} MiB larger");
}

/// An item's components are kept once in memory and written out with every
/// stack.
#[test]
#[ignore = "review: saves that grow for nearly no fuel"]
fn stacks_dont_multiply_in_the_save() {
    let (f, mut game) = server("review-stacks");
    let mut guests = [join_player(&mut game, "Alex")];
    let id = offline_uuid("Alex");
    let spawn = game.world_spawn;
    let (x, y, z) = (spawn.x & !15, 200, spawn.z & !15);
    command(&mut game, &format!("forceload add {} {} {} {}", x - 32, z - 32, x + 47, z + 47));
    for _ in 0..200 {
        step(&mut game, &mut guests);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let heavy = json!({"id": "stick", "components": {"minecraft:custom_data": {"a": "x".repeat(600_000)}}});
    let set = json!({"op": "player.set_slot", "player": id, "slot": "weapon.mainhand", "item": heavy});
    println!("one stack of 600 KB: {:?}", run(&mut game, set));
    command(&mut game, &format!("setblock {x} {y} {z} chest"));
    for i in 0..27 {
        command(&mut game, &format!("item replace block {x} {y} {z} container.{i} from entity Alex weapon.mainhand"));
    }
    command(&mut game, &format!("clone {x} {y} {z} {x} {y} {z} {} {y} {z}", x + 2));
    command(&mut game, &format!("clone {x} {y} {z} {} {y} {z} {x} {y} {}", x + 2, z + 2));
    let before = resident();
    let start = Instant::now();
    assert!(game.stop_server());
    println!(
        "4 chests of 27 such stacks: saved in {:.0} ms, the world takes {} MiB, {:.0} MiB more resident",
        start.elapsed().as_secs_f64() * 1000.0,
        folder_bytes(&f.0.join("world")) >> 20,
        resident() - before
    );
}

/// What a command's line names is kept until the game closes, also when it
/// is only read. A mod's command is for everyone unless it says otherwise,
/// so a guest without permissions can fill what all mods share.
#[test]
#[ignore = "review: a guest can use up the interned item components"]
fn a_guest_cant_fill_what_mods_may_keep() {
    let f = Folder::new("review-intern");
    let register = json!({"op": "command.register", "name": "sell", "args": [{"type": "item", "name": "what"}]});
    f.add("shop", &commander(&[register], &[], "", ""));
    let mut game = start_test_server(&f.0);
    let mut guests = [join_player(&mut game, "Alex")];
    step(&mut game, &mut guests);
    guests[0].send(Packet::Command("/sell stone[custom_data={a:1}] x".into())).unwrap();
    guests[0].flush().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    game.poll_lan();
    game.send_lan_state();
    std::thread::sleep(std::time::Duration::from_millis(20));
    for packet in guests[0].poll().unwrap() {
        if let Packet::Chat(line) = packet {
            println!("the guest reads: {line}");
        }
    }
    let kept = voxelcraft::interned::kept();
    let mut sent = 0;
    for _ in 0..100 {
        for _ in 0..64 {
            sent += 1;
            let line = format!("/sell stone[custom_data={{a:\"{sent:08}{}\"}}] x", "n".repeat(900));
            guests[0].send(Packet::Command(line)).unwrap();
        }
        guests[0].flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        step(&mut game, &mut guests);
        if game.online_guests().is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(50));
            println!("the guest is gone: {:?}", guests[0].poll().map(|all| all.iter().for_each(tell_goodbye)));
            panic!("after {sent} lines, {} KiB kept", (voxelcraft::interned::kept() - kept) >> 10);
        }
    }
    let grown = voxelcraft::interned::kept() - kept;
    let full = voxelcraft::mods::limits::INTERNED_BYTES as f64 / (grown as f64 / 100.0) / 20.0;
    println!("100 ticks of a guest's lines keep {} KiB more: mods can use no item after {full:.0} s", grown >> 10);
    assert!(grown < 1 << 20, "{grown} bytes");
}

/// Values no JSON number can be reach entities through `/execute store`:
/// its scale may be large enough to make the result infinite.
#[test]
#[ignore = "review: infinities in entities and their save, which holds"]
fn entities_stay_finite_and_load_again() {
    let (f, mut game) = server("review-nan");
    let mut guests = [join_player(&mut game, "Alex")];
    for _ in 0..200 {
        step(&mut game, &mut guests);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let spawn = game.world_spawn;
    // The largest there is: a thousand times as much is infinite.
    let huge = format!("1{}", "0".repeat(308));
    let thousand = "run scoreboard players get some many";
    ok(&mut game, json!({"op": "command.run", "command": "scoreboard objectives add many dummy"}));
    command(&mut game, "scoreboard players set some many 1000");
    let mut wrong = Vec::new();
    let paths = [
        "Health float",
        "AbsorptionAmount float",
        "Pos[1] double",
        "Motion[1] double",
        "Rotation[0] float",
        "Air short",
        "fall_distance double",
    ];
    for (i, path) in paths.iter().enumerate() {
        let (x, y, z) = (spawn.x + 2, spawn.y + 1, spawn.z + 2);
        command(
            &mut game,
            &format!("summon pig {x} {y} {z} {{Tags:[\"t{i}\"],PersistenceRequired:1b,Rotation:[1f,1f]}}"),
        );
        let store = format!("execute store result entity @e[tag=t{i},limit=1] {path} {huge} {thousand}");
        let answer = run(&mut game, json!({"op": "command.run", "command": store}));
        println!("{path}: {}", answer.unwrap());
    }
    let look = |game: &mut Game, when: &str, wrong: &mut Vec<String>| {
        for (i, path) in paths.iter().enumerate() {
            let line = format!("data get entity @e[tag=t{i},limit=1] {}", path.split(' ').next().unwrap());
            let shown = run(game, json!({"op": "command.run", "command": line})).unwrap().to_string();
            println!("{when} {path}: {shown}");
            if shown.contains("NaN") || shown.contains("nfinity") || shown.contains("No entity") {
                wrong.push(format!("{when} {path}: {shown}"));
            }
        }
    };
    look(&mut game, "set", &mut wrong);
    for _ in 0..60 {
        step(&mut game, &mut guests);
    }
    look(&mut game, "60 ticks later", &mut wrong);
    assert!(game.stop_server());
    drop(game);
    let mut game = start_test_server(&f.0);
    let mut guests = [join_player(&mut game, "Alex")];
    for _ in 0..200 {
        step(&mut game, &mut guests);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    look(&mut game, "loaded again", &mut wrong);
    assert_eq!(wrong, Vec::<String>::new());
}

/// A blast is paid for by who stands near it when it is asked for, and goes
/// off when the event is over: whoever is moved there in between is free.
#[test]
#[ignore = "review: explosions cost what is near them later"]
fn blasts_are_paid_for_by_who_they_reach() {
    let mut took = Vec::new();
    for (name, first) in [("review-blast-paid", true), ("review-blast-free", false)] {
        let f = Folder::new(name);
        f.add("puppet", &puppet());
        // Where the spawn is isn't known yet, so high above the origin.
        let blast = json!({"op": "world.explode", "level": HERE, "pos": [8.5, 200.0, 8.5], "power": 12.0, "break_blocks": false});
        let gather = json!({"op": "command.run", "command": "tp @e[tag=crowd] 8.5 205 8.5"});
        let mut all = vec![blast; 130];
        all.insert(if first { 0 } else { all.len() }, gather);
        f.add("bomber", &commander(&[], &all, "", ""));
        let mut game = start_test_server(&f.0);
        let mut guests = [join_player(&mut game, "Alex")];
        command(&mut game, "forceload add -16 -16 31 31");
        for _ in 0..200 {
            step(&mut game, &mut guests);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for _ in 0..2_000 {
            command(&mut game, "summon pig 8.5 260 8.5 {Tags:[\"crowd\"],NoAI:1b,NoGravity:1b}");
        }
        // Else the first blast kills them all.
        command(&mut game, "effect give @e[tag=crowd] resistance infinite 4");
        let mods = game.mods.server.clone();
        mods.refill();
        let start = Instant::now();
        let mut view = game.mod_view();
        let done = game.with_command_server(None, |server, _| {
            mods.call("bomber", Event::Message, json!({}), Some(Access { server, view: &mut view }))
        });
        let event = start.elapsed().as_secs_f64() * 1000.0;
        // Which sets off the blasts.
        let start = Instant::now();
        game.apply_mod_changes(view);
        let after = start.elapsed().as_secs_f64() * 1000.0;
        println!("{name}: the event took {event:.0} ms ({done:?}) and its blasts {after:.0} ms");
        let crowd = |game: &Game| {
            let all = game.mobs.entities.mobs.iter().filter(|m| m.tags.has("crowd"));
            format!("{} of the crowd are alive", all.filter(|m| m.alive()).count())
        };
        println!("{}", crowd(&game));
        took.push(after);
    }
    assert!(took[1] < 500.0, "{:.0} ms after one event", took[1]);
}

/// The books a guest writes are kept until the game closes as well, and the
/// count is one for players and mods.
#[test]
#[ignore = "review: a guest with a book uses up the interned item components"]
fn a_guest_with_a_book_doesnt_stop_what_mods_do() {
    let (_f, mut game) = server("review-book");
    let mut guests = [join_player(&mut game, "Alex")];
    step(&mut game, &mut guests);
    game.run_console_command("give Alex writable_book");
    let kept = voxelcraft::interned::kept();
    let probe = json!({"op": "command.run", "command": "time query gametime"});
    ok(&mut game, probe.clone());
    for tick in 0..1_200 {
        let pages = (0..100).map(|page| format!("{tick:06}{page:03}{}", "n".repeat(900))).collect();
        guests[0].send(Packet::Book { pages, title: None, offhand: false }).unwrap();
        guests[0].flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1));
        step(&mut game, &mut guests);
        if tick % 100 == 0 {
            println!("tick {tick}: {} MiB more", (voxelcraft::interned::kept() - kept) >> 20);
        }
        if let Err(e) = run(&mut game, probe.clone()) {
            panic!("command.run in tick {tick}: {e}");
        }
    }
}
