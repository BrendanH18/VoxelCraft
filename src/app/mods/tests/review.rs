//! Security review of v1.13: what a hostile mod or guest can do to a real
//! game. The library's part, which has no guests, is in
//! `src/mods/tests/review.rs`.

#[allow(clippy::duplicate_mod)]
#[path = "../../../../tests/fixtures/mods/commander.rs"]
mod commander;

use std::time::{Duration, Instant};

use super::*;
use commander::commander;
use voxelcraft::commands::offline_uuid;
use voxelcraft::interned::Guests;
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
        // The host gives up a guest who says nothing for 15 s.
        let _ = guest.send(Packet::Input(Default::default()));
        // Each poll reads 64 packets at most, and a flood has more answers.
        for _ in 0..8 {
            let _ = guest.poll().map(|all| all.iter().for_each(tell_goodbye));
        }
    }
}

/// Runs the game until it has done all that Alex sent, however slow the
/// machine and the network are, and returns the chat they read meanwhile.
#[track_caller]
fn catch_up(game: &mut Game, alex: &mut Connection) -> Vec<String> {
    alex.send(Packet::Chat("caught up".into())).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let mut read = Vec::new();
    loop {
        step(game, &mut []);
        for packet in alex.poll().unwrap() {
            match packet {
                Packet::Chat(line) if line == "<Alex> caught up" => return read,
                Packet::Chat(line) => read.push(line),
                _ => {}
            }
        }
        assert!(Instant::now() < until, "Alex is answered");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Runs the game until the land around a column is loaded, and what lives
/// there.
#[track_caller]
fn settle(game: &mut Game, guests: &mut [Connection], [x, z]: [i32; 2]) {
    let until = Instant::now() + Duration::from_secs(60);
    let around = [-16, 0, 16];
    while !around.iter().all(|dx| around.iter().all(|dz| game.world.column_loaded(x + dx, z + dz))) {
        assert!(Instant::now() < until, "the land loads");
        step(game, guests);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The entities of a chunk come in the tick after its blocks.
    step(game, guests);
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

/// `i32::MIN.abs()` is negative, which a range check once let through.
#[test]
fn a_spawn_point_outside_the_world_is_refused() {
    let (_f, mut game) = server("review-spawn");
    let _alex = join_player(&mut game, "Alex");
    let id = offline_uuid("Alex");
    let far = json!({"op": "player.spawn_point", "player": id, "pos": [i32::MIN, 100, i32::MIN]});
    let answer = run(&mut game, far);
    assert!(answer.as_ref().is_err_and(|e| e.contains("\"pos\"")), "{answer:?}");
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
    let count = |all: &mut Vec<Connection>, told: &mut Vec<usize>| {
        for (guest, told) in all.iter_mut().zip(told) {
            // Each poll reads 64 packets at most.
            for packet in (0..8).filter_map(|_| guest.poll().ok()).flatten() {
                if let Packet::Chat(line) | Packet::StyledChat(line) = packet {
                    *told += usize::from(line.contains("too much at once"));
                }
            }
        }
    };
    let started = Instant::now();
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
        count(&mut all, &mut told);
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
    // Each is told, which may still be under way.
    while told.contains(&0) {
        assert!(started.elapsed() < Duration::from_secs(60), "{told:?}");
        game.poll_lan();
        count(&mut all, &mut told);
        std::thread::sleep(Duration::from_millis(1));
    }
    // Once a second at most, by the clock, however long the ticks take.
    let most = started.elapsed().as_secs() as usize + 1;
    assert!(told.iter().all(|n| (1..=most).contains(n)), "{told:?} in {most} s");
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
    let (start, mut read) = (Instant::now(), Vec::new());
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
    // They are still in the game, and can do all that names no item.
    read.extend(catch_up(&mut game, &mut guests[0]));
    let grown = voxelcraft::interned::kept_here() - kept;
    let most = most_after(start);
    assert!(grown > Guests::EACH_AT_ONCE && grown < most + (256 << 10), "{grown} bytes");
    let last = read.last().unwrap();
    assert_eq!(last, "Error: That is too much new text; wait a while");
    assert_eq!(game.online_guests(), ["Alex"]);
}

/// What the game may keep for one guest who began at `start`.
fn most_after(start: Instant) -> usize {
    Guests::EACH_AT_ONCE + (start.elapsed().as_secs() as usize + 1) * Guests::EACH_A_SECOND
}

/// Values no JSON number can be reach entities through `/execute store`:
/// its scale may be large enough to make the result infinite.
#[test]
fn entities_stay_finite_and_load_again() {
    let (f, mut game) = server("review-nan");
    let mut guests = [join_player(&mut game, "Alex")];
    let spawn = game.world_spawn;
    settle(&mut game, &mut guests, [spawn.x, spawn.z]);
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
    settle(&mut game, &mut guests, [spawn.x, spawn.z]);
    look(&mut game, "loaded again", &mut wrong);
    assert_eq!(wrong, Vec::<String>::new());
}

/// Blasts go off when the mod's event is over, and it may have moved a crowd
/// there since it paid for them. It pays for that then, or they are left
/// out.
#[test]
fn blasts_are_paid_for_by_who_they_reach() {
    let f = Folder::new("review-blasts");
    f.add("puppet", &puppet());
    // Where the spawn is isn't known yet, so high above the origin.
    let blast =
        json!({"op": "world.explode", "level": HERE, "pos": [8.5, 200.0, 8.5], "power": 12.0, "break_blocks": false});
    let gather = json!({"op": "command.run", "command": "tp @e[tag=crowd] 8.5 205 8.5"});
    let mut all = vec![blast; BLASTS];
    all.push(gather);
    f.add("bomber", &commander(&[], &all, "", ""));
    f.add("recorder", &recorder(json!({"events": ["explosion"]}), ""));
    const BLASTS: usize = 40;
    let mut game = start_test_server(&f.0);
    let mut guests = [join_player(&mut game, "Alex")];
    command(&mut game, "forceload add -16 -16 31 31");
    settle(&mut game, &mut guests, [8, 8]);
    let mods = game.mods.server.clone();
    let bomb = |game: &mut Game| {
        mods.refill();
        let start = Instant::now();
        let mut view = game.mod_view();
        game.with_command_server(None, |server, _| {
            mods.call("bomber", Event::Message, json!({}), Some(Access { server, view: &mut view }))
        })
        .unwrap()
        .unwrap();
        game.apply_mod_changes(view);
        println!("{:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        let before = mods.with_me("recorder", |me| me.storage.keys("").count()).unwrap();
        game.deliver_mod_events();
        mods.with_me("recorder", |me| me.storage.keys("").count()).unwrap() - before
    };
    assert_eq!(bomb(&mut game), BLASTS, "all of them, with nobody near");
    for _ in 0..500 {
        command(&mut game, "summon pig 8.5 260 8.5 {Tags:[\"crowd\"],NoAI:1b,NoGravity:1b}");
    }
    // Else the first blast kills them all.
    command(&mut game, "effect give @e[tag=crowd] resistance infinite 4");
    let done = bomb(&mut game);
    // Each takes 8 million fuel now.
    assert!((1..BLASTS / 2).contains(&done), "{done} went off");
    assert!(game.mods.server.is_running("bomber"));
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
    let (start, mut last, mut books) = (Instant::now(), written(&game), 0);
    // 360 KB each.
    for tick in 0..60 {
        let pages = (0..100).map(|page| format!("{tick:06}{page:03}{}", "n".repeat(900))).collect();
        guests[0].send(Packet::Book { pages, title: None, offhand: false }).unwrap();
        catch_up(&mut game, &mut guests[0]);
        let now = written(&game);
        books += usize::from(now != last);
        last = now;
    }
    // How many more were taken depends on how long it took: that is `grown`.
    assert!((20..60).contains(&books), "{books} of 60 books were taken");
    let grown = voxelcraft::interned::kept_here() - kept;
    assert!(grown > Guests::EACH_AT_ONCE / 2 && grown < most_after(start) + (1 << 20), "{grown} bytes");
    // Other tests' mods may keep a little at the same time.
    assert!(voxelcraft::interned::kept_by_mods() - mods < 4 << 20);
    ok(&mut game, probe);
}
