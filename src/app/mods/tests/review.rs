//! Security review of v1.13: what a hostile mod or guest can do to a real
//! game. Each test states what should hold and is ignored, since it fails
//! or only prints a measurement today.
//! Each needs a process of its own, since what is interned counts for all:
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

/// What `Game::server_step` does for each tick, and the guests' own side.
fn step(game: &mut Game, guests: &mut [Connection]) {
    game.poll_lan();
    let centers = game.agents.chunk_loading_positions(&game.gamerules);
    game.world.set_player_centers(&centers);
    game.world.update_background();
    game.world.update_block_light();
    game.tick();
    game.send_lan_state();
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

/// How many ticks a mod that looks at chat lives while guests send as many
/// lines as the host reads: 64 from each at every poll.
fn lives(name: &str, spin: u32, guests: usize, polls: usize) -> Option<usize> {
    let f = Folder::new(name);
    let init = r#"(drop (call $call (i32.const 0) (i32.const 53)))"#;
    let event = format!(
        "(global.set $n (i32.const 0))
         (loop $l (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const {spin}))))"
    );
    // `module` has no data, so the request is written byte by byte.
    let request = r#"{"op":"events.subscribe","events":["before.chat"]}   "#;
    assert_eq!(request.len(), 53);
    let text: String =
        request.bytes().enumerate().map(|(i, b)| format!("(i32.store8 (i32.const {i}) (i32.const {b}))")).collect();
    f.add("filter", &module(&format!("{text}{init}"), &event));
    let mut game = start_test_server(&f.0);
    let mut all: Vec<Connection> = (0..guests).map(|i| join_player(&mut game, &format!("Guest{i}"))).collect();
    step(&mut game, &mut all);
    assert!(game.mods.server.wants_before(Event::Chat));
    for tick in 0..400 {
        for _ in 0..polls {
            for guest in &mut all {
                for i in 0..64 {
                    guest.send(Packet::Chat(format!("{i}"))).unwrap();
                }
                guest.flush().unwrap();
                let _ = guest.poll();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            game.poll_lan();
        }
        step(&mut game, &mut all);
        if !game.mods.server.is_running("filter") {
            println!("{guests} guests, {polls} polls a tick, {spin} loops a line: stopped in tick {tick}");
            return Some(tick);
        }
    }
    println!("{guests} guests, {polls} polls a tick, {spin} loops a line: still running after 400 ticks");
    None
}

/// Chat has no limit, and a mod that hears `before.chat` pays for each line.
#[test]
#[ignore = "review: guests can have a mod stopped"]
fn guests_who_flood_the_chat_dont_stop_a_mod() {
    // About 40,000 fuel a line: what reading the event as JSON and looking
    // for a few words takes.
    let one = lives("review-chat-1", 8_000, 1, 1);
    let two = lives("review-chat-2", 8_000, 4, 1);
    let window = lives("review-chat-3", 8_000, 2, 3);
    assert_eq!((one, two, window), (None, None, None));
}

/// What a command's line names is kept until the game closes, also when it
/// is only read. A mod's command is for everyone unless it says otherwise,
/// so a guest without permissions could fill the memory, and what all mods
/// share with it. Now they wait.
#[test]
fn a_guest_cant_fill_what_mods_may_keep() {
    let f = Folder::new("review-intern");
    let register = json!({"op": "command.register", "name": "sell", "args": [{"type": "item", "name": "what"}]});
    f.add("shop", &commander(&[register], &[], "", ""));
    let mut game = start_test_server(&f.0);
    let mut guests = [join_player(&mut game, "Alex")];
    step(&mut game, &mut guests);
    let kept = voxelcraft::interned::kept_here();
    // Each poll reads 64 packets at most.
    let chat = |guest: &mut Connection| -> Vec<String> {
        let all = (0..8).flat_map(|_| guest.poll().unwrap());
        all.filter_map(|p| if let Packet::Chat(line) = p { Some(line) } else { None }).collect()
    };
    let mut read = Vec::new();
    // About 4 KiB each, and 64 a tick.
    for tick in 0..50 {
        for i in 0..64 {
            let line = format!("/sell stone[custom_data={{a:\"{tick:04}{i:04}{}\"}}] x", "n".repeat(900));
            guests[0].send(Packet::Command(line)).unwrap();
        }
        guests[0].send(Packet::Command("close".into())).unwrap();
        guests[0].flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        step(&mut game, &mut []);
        read.extend(chat(&mut guests[0]));
    }
    let grown = voxelcraft::interned::kept_here() - kept;
    let most = voxelcraft::interned::Guest::AT_ONCE;
    assert!(grown > most && grown < most + (256 << 10), "{grown} bytes");
    let last = read.last().unwrap();
    assert_eq!(last, "Error: That is too much new text; wait a while");
    // They are still in the game, and can do all that names no item.
    assert_eq!(game.online_guests(), ["Alex"]);
    guests[0].send(Packet::Chat("hello".into())).unwrap();
    guests[0].flush().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    step(&mut game, &mut []);
    assert!(chat(&mut guests[0]).contains(&"<Alex> hello".to_owned()));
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

/// The books a guest writes are kept until the game closes as well. They
/// don't count for the mods, and there are only so many.
#[test]
fn a_guest_with_a_book_doesnt_stop_what_mods_do() {
    let (_f, mut game) = server("review-book");
    let mut guests = [join_player(&mut game, "Alex")];
    step(&mut game, &mut guests);
    game.run_console_command("give Alex writable_book");
    let (kept, mods) = (voxelcraft::interned::kept_here(), voxelcraft::interned::kept_by_mods());
    let probe = json!({"op": "command.run", "command": "time query gametime"});
    let written = |game: &Game| match game.agents.players["Alex"].agent.session.inventory.slots[0].unwrap().payload {
        Some(payload) => format!("{:?}", payload.get()),
        None => String::new(),
    };
    let (mut last, mut books) = (written(&game), 0);
    // 360 KB each.
    for tick in 0..60 {
        let pages = (0..100).map(|page| format!("{tick:06}{page:03}{}", "n".repeat(900))).collect();
        guests[0].send(Packet::Book { pages, title: None, offhand: false }).unwrap();
        guests[0].flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1));
        step(&mut game, &mut guests);
        let now = written(&game);
        books += usize::from(now != last);
        last = now;
    }
    // A packet may arrive a tick late.
    std::thread::sleep(std::time::Duration::from_millis(20));
    step(&mut game, &mut guests);
    assert!(books >= 20 && !written(&game).contains("000059000n"), "{books} books, and the last was refused");
    let grown = voxelcraft::interned::kept_here() - kept;
    let most = voxelcraft::interned::Guest::AT_ONCE;
    assert!(grown > most / 2 && grown < most + (1 << 20), "{grown} bytes");
    // Other tests' mods may keep a little at the same time.
    assert!(voxelcraft::interned::kept_by_mods() - mods < 4 << 20);
    ok(&mut game, probe);
}
