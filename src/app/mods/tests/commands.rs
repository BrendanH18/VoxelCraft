//! v1.13 Track 7: mods' commands in every place commands run, with a real
//! guest over a real connection, and what mods do to scores, sounds and
//! particles in a real game.

#[path = "../../../../tests/fixtures/mods/commander.rs"]
mod commander;

use std::time::{Duration, Instant};

use super::*;
use commander::commander;
use voxelcraft::agent::unknown_command;
use voxelcraft::commands::function::{FunctionLibrary, Functions, Schedule};
use voxelcraft::commands::offline_uuid;
use voxelcraft::lan::{Connection, Packet};

/// A request to register `/<name>`.
fn register(name: &str, more: Value) -> Value {
    let mut request = json!({"op": "command.register", "name": name});
    for (k, v) in more.as_object().unwrap() {
        request[k] = v.clone();
    }
    request
}

/// `/try [<from>]`, for everyone.
fn try_it() -> Value {
    let args = json!([{"type": "word", "name": "from", "optional": true}]);
    register("try", json!({"args": args, "description": "Says where it ran"}))
}

/// A mod `gems` with `/try`, `/secret` (for operators) and `/pick <gem>`.
fn gems(f: &Folder) {
    let secret = register("secret", json!({"permission": 2}));
    let pick = json!({"type": "choice", "name": "gem", "choices": ["ruby", "opal"]});
    let init = [try_it(), secret, register("pick", json!({"args": [pick]}))];
    f.add("gems", &commander(&init, &[], r#"{"result": 3, "feedback": {"text": "Tried", "color": "green"}}"#, ""));
}

/// What the `from` of each `/try` was, and who ran it.
fn tries(game: &Game) -> Vec<(String, Option<String>)> {
    let events = game.mods.server.with_me("gems", |me| {
        let keys: Vec<String> = me.storage.keys("").map(str::to_owned).collect();
        keys.iter().map(|k| me.storage.get(k).unwrap()).collect::<Vec<_>>()
    });
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let events = events.unwrap();
    events.iter().map(|e| (text(&e["args"]["from"]).unwrap_or_default(), text(&e["player"]))).collect()
}

/// Functions of a pack `t`, without a pack.
fn functions(game: &mut Game, list: &[(&str, &str)], tick: &str) {
    let files = list.iter().map(|(id, text)| (format!("t:{id}"), text.as_bytes().to_vec())).collect();
    let tag = json!({"values": [tick]}).to_string().into_bytes();
    let library = FunctionLibrary::from_files(files, vec![("minecraft:tick".into(), tag)]);
    assert_eq!(library.errors, Vec::<String>::new());
    game.functions = Functions::new(library, Schedule::default());
}

fn console(game: &mut Game, line: &str) -> Vec<String> {
    game.run_console_command(line).iter().map(ToString::to_string).collect()
}

/// Sends `packet` for a guest and returns what comes back before the
/// answer to a last question, which the game answers in order.
fn exchange(game: &mut Game, guest: &mut Connection, packet: Packet) -> Vec<Packet> {
    guest.send(packet).unwrap();
    guest.send(Packet::CommandSuggestion { id: u32::MAX, command: "/h".into() }).unwrap();
    guest.flush().unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let mut out = Vec::new();
    loop {
        game.poll_lan();
        for packet in guest.poll().unwrap() {
            match packet {
                Packet::CommandSuggestions { id: u32::MAX, .. } => return out,
                other => out.push(other),
            }
        }
        assert!(Instant::now() < until, "an answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A guest who has read that they joined.
fn join(game: &mut Game, name: &str) -> Connection {
    let mut guest = join_player(game, name);
    guest_says(game, &mut guest, "/list");
    guest
}

/// The lines a guest reads after a command, and how they went over the wire.
fn guest_says(game: &mut Game, guest: &mut Connection, line: &str) -> (Vec<String>, String) {
    let mut wire = String::new();
    let mut lines = Vec::new();
    for packet in exchange(game, guest, Packet::Command(line.into())) {
        match packet {
            Packet::Chat(line) => lines.push(line),
            Packet::StyledChat(json) => {
                lines.push(voxelcraft::text::decode(&json).to_string());
                wire += &json;
            }
            _ => {}
        }
    }
    (lines, wire)
}

/// What a guest is offered for a line, through the connection.
fn guest_offered(game: &mut Game, guest: &mut Connection, line: &str) -> (usize, Vec<String>) {
    // One question is answered in a poll, the last: ask alone.
    guest.send(Packet::CommandSuggestion { id: 5, command: line.into() }).unwrap();
    guest.flush().unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        game.poll_lan();
        for packet in guest.poll().unwrap() {
            if let Packet::CommandSuggestions { id: 5, start, words } = packet {
                return (start.into(), words);
            }
        }
        assert!(Instant::now() < until, "an answer to {line}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Sets a command block that runs `/try block` at every tick near `name`.
fn command_block(game: &mut Game, name: &str) -> glam::IVec3 {
    let mut at = game.agents.players[name].agent.session.player.pos.floor().as_ivec3();
    at.y = 70;
    game.world.load_test_column(glam::IVec2::new(at.x, at.z).div_euclid(glam::IVec2::splat(32)), 60);
    let set = format!("setblock {} {} {} repeating_command_block{{Command:\"try block\",auto:1b}}", at.x, at.y, at.z);
    assert!(console(game, &set)[0].starts_with("Changed the block"));
    at
}

#[test]
fn a_command_runs_everywhere_commands_run_on_a_server() {
    let f = Folder::new("everywhere");
    gems(&f);
    let mut game = start_test_server(&f.0);
    assert_eq!(console(&mut game, "try console"), ["Tried"]);
    assert_eq!(console(&mut game, "/gems:try console-long"), ["Tried"]);
    let mut alex = join(&mut game, "Alex");
    let uuid = Some(offline_uuid("Alex"));
    assert_eq!(guest_says(&mut game, &mut alex, "/try guest").0, ["Tried"]);
    assert_eq!(tries(&game), [("console".into(), None), ("console-long".into(), None), ("guest".into(), uuid.clone())]);

    // Functions, in functions, behind `execute` and `return`, and later.
    let list = [
        ("f", "try function\nexecute as @a run try executed\nschedule function t:later 2t"),
        ("later", "try scheduled"),
        ("r", "return run try returned"),
        ("t", "try ticked"),
    ];
    functions(&mut game, &list, "t:t");
    console(&mut game, "scoreboard objectives add n dummy");
    let before = tries(&game).len();
    console(&mut game, "function t:f");
    console(&mut game, "execute store result score x n run function t:r");
    assert_eq!(console(&mut game, "scoreboard players get x n"), ["x has 3 [n]"]);
    let ran = tries(&game).split_off(before);
    assert_eq!(ran, [("function".into(), None), ("executed".into(), uuid.clone()), ("returned".into(), None)]);
    for _ in 0..4 {
        game.tick();
    }
    let ran: Vec<String> = tries(&game).split_off(before + 3).into_iter().map(|(from, _)| from).collect();
    assert_eq!(ran.iter().filter(|r| *r == "scheduled").count(), 1, "{ran:?}");
    assert_eq!(ran.iter().filter(|r| *r == "ticked").count(), 4, "{ran:?}");
    game.functions = Functions::default();

    // A command block.
    let at = command_block(&mut game, "Alex");
    for _ in 0..5 {
        game.tick();
    }
    let blocks = tries(&game).into_iter().filter(|t| *t == ("block".into(), None)).count();
    assert!((2..=5).contains(&blocks), "{blocks}");
    let said = console(&mut game, &format!("data get block {} {} {} SuccessCount", at.x, at.y, at.z));
    assert!(said[0].ends_with(": 1"), "{said:?}");
    assert!(game.stop_server());
}

#[test]
fn a_servers_players_have_commands_by_their_level() {
    let f = Folder::new("levels");
    gems(&f);
    let mut game = start_test_server(&f.0);
    let mut alex = join(&mut game, "Alex");
    let refused = unknown_command("/secret").to_vec();
    assert_eq!(guest_says(&mut game, &mut alex, "/secret").0, refused);
    assert_eq!(guest_says(&mut game, &mut alex, "/give").0[0], refused[0], "as one of the game's");
    assert_eq!(guest_offered(&mut game, &mut alex, "/gems:"), (1, vec!["gems:pick".into(), "gems:try".into()]));
    assert_eq!(guest_offered(&mut game, &mut alex, "/sec").1, Vec::<String>::new());
    assert!(!guest_says(&mut game, &mut alex, "/help").0.iter().any(|l| l.contains("secret")));
    console(&mut game, "op Alex");
    guest_says(&mut game, &mut alex, "/list");
    assert_eq!(guest_says(&mut game, &mut alex, "/secret").0, ["Tried"]);
    assert_eq!(guest_offered(&mut game, &mut alex, "/sec"), (1, vec!["secret".into()]));
    assert!(guest_says(&mut game, &mut alex, "/help").0.contains(&"/secret".into()));

    // What a guest types: choices, errors in red with the place, colours.
    assert_eq!(guest_offered(&mut game, &mut alex, "/pick r"), (6, vec!["ruby".into()]));
    assert_eq!(guest_offered(&mut game, &mut alex, "/execute run pick "), (18, vec!["opal".into(), "ruby".into()]));
    let (lines, wire) = guest_says(&mut game, &mut alex, "/pick jade");
    assert_eq!(lines, ["Incorrect argument for command", "pick jade<--[HERE]"]);
    assert!(wire.contains("red") && wire.contains("underlined"), "{wire}");
    let (lines, wire) = guest_says(&mut game, &mut alex, "/pick opal");
    assert_eq!(lines, ["Tried"]);
    assert!(wire.contains("green"), "{wire}");

    // Its place in /help, and its own page.
    let help = console(&mut game, "help");
    let at = |line: &str| help.iter().position(|l| l == line).unwrap_or_else(|| panic!("{line}: {help:?}"));
    assert!(at("/pick <gem>") < at("/try [<from>]") && at("/scoreboard (objectives|players)") < at("/secret"));
    assert!(help.iter().all(|l| !l.contains("gems:")), "each once");
    assert_eq!(console(&mut game, "help try"), ["/try [<from>]", "Says where it ran"]);
    assert_eq!(console(&mut game, "help gems:try"), ["/gems:try [<from>]", "Says where it ran"]);
    assert_eq!(console(&mut game, "help tri"), ["Unknown command or insufficient permissions"]);
    // Gone with its mod.
    game.mods.server.stop("gems", "enough");
    assert_eq!(console(&mut game, "try")[0], refused[0]);
    assert_eq!(guest_offered(&mut game, &mut alex, "/gems:").1, Vec::<String>::new());
    assert!(!console(&mut game, "help").iter().any(|l| l.starts_with("/try") || l.starts_with("/pick")));
}

#[test]
fn a_desktop_host_a_seat_and_a_lan_guest_use_the_same_commands() {
    let f = Folder::new("desktop-commands");
    gems(&f);
    let mut game = f.desktop(f.installed(), true);
    game.allow_commands = true;
    let last = |game: &Game, n: usize| -> Vec<String> {
        game.console.lines.iter().rev().take(n).rev().map(|l| l.to_string()).collect()
    };
    game.submit_line("/try chat".into());
    assert_eq!(last(&game, 2), ["/try chat", "Tried"]);
    // Without the slash a world of one's own still takes it, as others.
    game.submit_line("try bare".into());
    game.submit_line("/pick".into());
    assert_eq!(last(&game, 2), ["Unknown or incomplete command. See below for error", "pick<--[HERE]"]);
    for (typed, tab) in [("/gems:t", "/gems:try"), ("/pick o", "/pick opal"), ("/help gems:p", "/help gems:pick")] {
        game.console.input = typed.into();
        game.request_suggestions(true);
        assert_eq!(game.console.input, tab);
    }
    game.console.input.clear();

    // A controller player.
    game.virtual_pad("none");
    let seat = "Player2".to_owned();
    game.run_pad_command(&seat, "/try seat");
    assert_eq!(last(&game, 1), ["Tried"]);

    // A guest, whose cheats Open to LAN decides.
    game.open_lan("127.0.0.1:0".parse().unwrap()).unwrap();
    let mut alex = join(&mut game, "Alex");
    assert_eq!(guest_says(&mut game, &mut alex, "/try lan").0, ["Tried"]);
    game.lan.cheats = false;
    assert_eq!(guest_says(&mut game, &mut alex, "/secret").0, unknown_command("/secret"));
    assert_eq!(guest_offered(&mut game, &mut alex, "/gems:s").1, Vec::<String>::new());
    game.lan.cheats = true;
    assert_eq!(guest_says(&mut game, &mut alex, "/secret").0, ["Tried"]);
    assert_eq!(guest_offered(&mut game, &mut alex, "/gems:s"), (1, vec!["gems:secret".into()]));

    let who = |name: &str| Some(offline_uuid(name));
    let host = who(&game.lan.profile);
    assert_eq!(
        tries(&game).into_iter().filter(|(from, _)| !from.is_empty()).collect::<Vec<_>>(),
        [
            ("chat".into(), host.clone()),
            ("bare".into(), host),
            ("seat".into(), who(&seat)),
            ("lan".into(), who("Alex"))
        ]
    );

    // A world without commands keeps those of level 0.
    game.allow_commands = false;
    game.submit_line("/secret".into());
    assert_eq!(last(&game, 2), unknown_command("/secret"));
    game.submit_line("/try".into());
    assert_eq!(last(&game, 1), ["Tried"]);
    game.close_mods();
}

#[test]
fn a_mod_can_refuse_what_is_typed_and_hears_the_rest() {
    let f = Folder::new("typed");
    f.add("gems", &commander(&[try_it()], &[], r#"{"feedback": "Tried"}"#, ""));
    f.add("recorder", &recorder(json!({"events": ["command"]}), ""));
    let mut game = start_test_server(&f.0);
    let mut alex = join(&mut game, "Alex");
    functions(&mut game, &[("f", "try inside\nsay inside"), ("t", "")], "t:t");
    console(&mut game, "/function t:f");
    guest_says(&mut game, &mut alex, "/try it out");
    guest_says(&mut game, &mut alex, "/try it");
    guest_says(&mut game, &mut alex, "/nothing_like_it");
    command_block(&mut game, "Alex");
    for _ in 0..3 {
        game.tick();
    }
    assert!(tries(&game).iter().any(|(from, _)| from == "block"));
    game.close_mods();
    game.save();
    let heard = f.stored("recorder");
    let texts: Vec<_> = heard.iter().map(|e| (e["text"].as_str().unwrap(), e["player"].as_str())).collect();
    let uuid = offline_uuid("Alex");
    let uuid = Some(uuid.as_str());
    // Only what was typed, right or wrong; nothing a function or a block ran.
    let typed =
        [("list", uuid), ("function t:f", None), ("try it out", uuid), ("try it", uuid), ("nothing_like_it", uuid)];
    assert_eq!(texts[..5], typed);
    assert!(texts.len() == 6 && texts[5].0.starts_with("setblock"), "{texts:?}");
    assert_eq!((&heard[0]["event"], &heard[0]["level"]), (&json!("command"), &json!("minecraft:overworld")));
    assert_eq!(heard[0]["pos"].as_array().unwrap().len(), 3);
    drop(alex);
    drop(game);

    // One that refuses everything typed.
    let f = Folder::new("refused");
    f.add("gems", &commander(&[try_it()], &[], r#"{"feedback": "Tried"}"#, ""));
    f.add("recorder", &recorder(json!({"events": ["before.command", "command"]}), r#"{"cancel": true}"#));
    let mut game = start_test_server(&f.0);
    let mut alex = join(&mut game, "Alex");
    functions(&mut game, &[("t", "try ticked")], "t:t");
    for line in ["try console", "stop", "help", "nothing_like_it", "op Alex"] {
        assert_eq!(console(&mut game, line), Vec::<String>::new(), "{line}");
    }
    for line in ["/try guest", "/help", "/nothing_like_it", "/list"] {
        assert_eq!(guest_says(&mut game, &mut alex, line).0, Vec::<String>::new(), "{line}");
    }
    assert!(!game.server_stopping());
    game.tick();
    // A function's commands aren't asked about.
    assert_eq!(tries(&game), [("ticked".into(), None)]);
    game.close_mods();
    game.save();
    let heard = f.stored("recorder");
    assert_eq!(names(&heard), ["before.command"; 10], "and no \"command\" after a refusal");
}

#[test]
fn a_seat_and_the_host_can_be_refused_too() {
    let f = Folder::new("refused-desktop");
    f.add("gems", &commander(&[try_it()], &[], r#"{"feedback": "Tried"}"#, ""));
    f.add("recorder", &recorder(json!({"events": ["before.command"]}), r#"{"cancel": true}"#));
    let mut game = f.desktop(f.installed(), true);
    game.allow_commands = true;
    game.virtual_pad("none");
    let seat = "Player2".to_owned();
    let before = game.console.lines.len();
    game.execute_line("/try chat");
    game.execute_line("/time set noon");
    game.run_pad_command(&seat, "/try seat");
    assert_eq!((game.console.lines.len(), tries(&game).len()), (before, 0));
    // Chat isn't a command once others can read it.
    game.open_lan("127.0.0.1:0".parse().unwrap()).unwrap();
    let before = game.console.lines.len();
    game.execute_line("hello");
    assert!(game.console.lines.len() > before);
    game.close_mods();
}

/// The pack registries are the process's own, so in one of its own.
#[test]
fn functions_find_a_command_before_and_after_it_is_there() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("packs");
    gems(&f);
    f.add("puppet", &puppet());
    let pack = "world/datapacks/t";
    f.put(&format!("{pack}/pack.mcmeta"), voxelcraft::datapack::repository::new_pack_mcmeta("test").as_ref());
    for (name, text) in [("early", "try early"), ("late", "later"), ("loaded", "try loaded"), ("ours", "say hi")] {
        f.put(&format!("{pack}/data/t/function/{name}.mcfunction"), text.as_bytes());
    }
    f.put(&format!("{pack}/data/minecraft/tags/function/load.json"), br#"{"values": ["t:loaded"]}"#);
    let mut game = start_test_server(&f.0);
    let count = |game: &Game, from: &str| tries(game).iter().filter(|(f, _)| f == from).count();
    game.tick();
    assert_eq!(count(&game, "loaded"), 1);
    // vc_init's command is there before the functions are read.
    console(&mut game, "function t:early");
    assert_eq!(count(&game, "early"), 1);
    let unknown = console(&mut game, "function t:late");
    assert_eq!(unknown[0], "Unknown function t:late");

    // One that comes later is there from the next tick on.
    ask(&game, register("later", json!({"permission": 4})));
    game.tick();
    let said = console(&mut game, "function t:late");
    // A function runs at level 2, whoever calls it.
    assert_eq!(said[0], "Unknown function t:late", "{said:?}");
    ask(&game, register("later2", json!({})));
    f.put(&format!("{pack}/data/t/function/late.mcfunction"), b"later2");
    game.tick();
    assert_eq!(console(&mut game, "function t:late")[0], "Unknown function t:late", "the files are read by /reload");
    assert_eq!(console(&mut game, "reload"), ["Reloading!"]);
    game.tick();
    let said = console(&mut game, "function t:late");
    assert!(!said[0].starts_with("Unknown"), "{said:?}");
    assert_eq!(count(&game, "loaded"), 2, "once more, for /reload alone");
    console(&mut game, "function t:early");
    assert_eq!(count(&game, "early"), 2);

    // Gone with the mod, as if the pack had been read without it, but not
    // at once: they were parsed a moment ago.
    game.mods.server.stop("gems", "enough");
    assert_eq!(console(&mut game, "function t:early"), ["Running function t:early"]);
    game.tick();
    assert!(game.mods.parse_in > 0);
    assert_eq!(console(&mut game, "function t:early"), ["Running function t:early"]);
    while game.mods.parse_in > 0 {
        game.tick();
    }
    assert_eq!(console(&mut game, "function t:early")[0], "Unknown function t:early");
    assert!(!console(&mut game, "function t:ours")[0].starts_with("Unknown"));

    // A mod that adds one in every tick has them parsed no more often.
    let (mut parsed, mut last) = (0, game.mods.parse_in);
    for i in 0..120 {
        ask(&game, register(&format!("more{i}"), json!({})));
        game.tick();
        parsed += u32::from(game.mods.parse_in > last);
        last = game.mods.parse_in;
    }
    assert_eq!(parsed, 2);
    assert!(game.stop_server());
}

#[test]
fn scores_a_mod_sets_are_saved_shown_and_read_again() {
    let f = Folder::new("scores");
    f.add("puppet", &puppet());
    let mut game = start_test_server(&f.0);
    let mut alex = join(&mut game, "Alex");
    let title = json!({"text": "Gems", "color": "gold"});
    for request in [
        json!({"op": "score.objective", "action": "create", "name": "gems", "title": title}),
        json!({"op": "score.display", "slot": "sidebar", "objective": "gems"}),
        json!({"op": "score.set", "objective": "gems", "holder": offline_uuid("Alex"), "value": 41}),
        json!({"op": "score.add", "objective": "gems", "holder": "Alex", "value": 1}),
        json!({"op": "score.set", "objective": "gems", "holder": "#bank", "value": -5}),
    ] {
        ask(&game, request);
    }
    game.tick();
    assert_eq!(console(&mut game, "scoreboard players get Alex gems"), ["Alex has 42 [Gems]"]);
    // The guest's own screen has the sidebar.
    let marker = (game.day_time + 0.125).fract();
    game.day_time = marker;
    game.send_lan_state();
    let until = Instant::now() + Duration::from_secs(20);
    'wait: loop {
        for packet in alex.poll().unwrap() {
            if let Packet::State(state) = packet
                && state.to_string().contains("Gems")
                && state.to_string().contains("#bank")
            {
                break 'wait;
            }
        }
        game.poll_lan();
        assert!(Instant::now() < until, "the sidebar reaches the guest");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(game.stop_server());
    drop((alex, game));

    let mut game = start_test_server(&f.0);
    assert_eq!(console(&mut game, "scoreboard players get Alex gems"), ["Alex has 42 [Gems]"]);
    assert_eq!(console(&mut game, "scoreboard players get #bank gems"), ["#bank has -5 [Gems]"]);
    // Alex isn't there, and the UUID still finds the score.
    let request = json!({"op": "score.add", "objective": "gems", "holder": offline_uuid("Alex"), "value": 8});
    ask(&game, request);
    game.tick();
    assert_eq!(console(&mut game, "scoreboard players get Alex gems"), ["Alex has 50 [Gems]"]);
}

#[test]
fn sounds_and_particles_reach_the_host_and_a_real_guest() {
    let f = Folder::new("effects");
    f.add("puppet", &puppet());
    let mut game = f.desktop(f.installed(), true);
    game.open_lan("127.0.0.1:0".parse().unwrap()).unwrap();
    let mut alex = join(&mut game, "Alex");
    let at = game.session.player.pos;
    game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = at;
    let ear = crate::audio::named_tests::Ear::new(&mut game.audio, None);
    let level = "minecraft:overworld";
    ask(
        &game,
        json!({"op": "effect.sound", "sound": "block.bell.use", "level": level, "pos": at.to_array(), "pitch": 0.5}),
    );
    ask(&game, json!({"op": "effect.particle", "particle": "heart", "level": level, "pos": at.to_array(), "count": 3}));
    ask(&game, json!({"op": "effect.sound", "sound": "gems:ping", "players": ["Alex"]}));
    ask(&game, json!({"op": "effect.stop_sound", "category": "music", "players": [offline_uuid("Alex")]}));
    game.poll_mods();
    assert_eq!(ear.heard().len(), 1, "the host hears the bell alone");
    game.tick_particles();

    let marker = (game.day_time + 0.125).fract();
    game.day_time = marker;
    game.send_lan_state();
    let until = Instant::now() + Duration::from_secs(20);
    let (mut shown, mut particles) = (Vec::new(), false);
    loop {
        let mut done = false;
        for packet in alex.poll().unwrap() {
            if let Packet::State(state) = packet {
                shown.extend(state["shown"].as_array().cloned().unwrap_or_default());
                particles |= state["effects"].as_array().is_some_and(|p| !p.is_empty());
                done |= state["time"] == marker;
            }
        }
        if done {
            break;
        }
        assert!(Instant::now() < until, "a snapshot");
        std::thread::sleep(Duration::from_millis(1));
    }
    let shown: Vec<_> = shown.iter().map(|s| (s[0].as_str().unwrap(), s[1].clone())).collect();
    assert_eq!(shown, [("sound", json!("block.bell.use")), ("sound", json!("gems:ping")), ("stopsound", json!(1))]);
    assert!(particles, "the guest sees the hearts");
    game.close_mods();
}

#[test]
fn mod_commands_follow_the_custom_world_spawn_in_one_batch_and_after_reopening() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("mod-spawn");
    f.add("puppet", &puppet());
    let generator = crate::world::world_type::WorldKind::Default.to_json();
    let home = json!({"type": "minecraft:overworld", "generator": generator});
    f.put("mods/puppet/data/puppet/dimension/home.json", home.to_string().as_bytes());
    let mut game = start_test_server(&f.0);
    let home = Dimension::from_id("puppet:home").unwrap();
    assert!(game.level_index(home).is_none());
    let mark = json!({"op": "command.run", "command": "forceload add ~ ~"});
    // All four operations share one View, copied before the spawn changed.
    ask(&game, json!({"op": "command.run", "command": "execute in puppet:home run setworldspawn 32 80 -32"}));
    ask(&game, mark.clone());
    ask(&game, json!({"op": "command.run", "command": "forceload add ~ ~", "at": {"pos": [-48, 70, 16]}}));
    ask(&game, json!({"op": "command.run", "command": "setworldspawn ~16 ~2 ~48"}));
    game.poll_mods();
    assert_eq!(game.world_spawn_dimension, home);
    assert_eq!(game.world_spawn, glam::IVec3::new(48, 82, 16));
    assert!(game.world.forced.is_empty());
    let level = &game.levels[game.level_index(home).unwrap()];
    assert_eq!(level.world.forced, [(2, -2), (-3, 1)].into());
    assert!(game.stop_server());
    drop(game);

    let mut game = start_test_server(&f.0);
    ask(&game, mark);
    game.poll_mods();
    assert!(game.world.forced.is_empty());
    let level = &game.levels[game.level_index(home).unwrap()];
    assert_eq!(level.world.forced, [(2, -2), (-3, 1), (3, 1)].into());
    assert!(game.stop_server());
}

#[test]
fn a_mod_runs_commands_in_the_real_game() {
    let f = Folder::new("run-real");
    let run = |line: &str| json!({"op": "command.run", "command": line});
    let lines = [
        run("time set 6000"),
        run("weather thunder"),
        run("gamerule keep_inventory true"),
        run("say from the mod"),
        run("execute as @a run stop"),
        run("whitelist on"),
        run("tellraw @a \"hello\""),
        run("tag Alex add seen"),
    ];
    f.add("gems", &commander(&[register("try", json!({}))], &lines, "", ""));
    let mut game = start_test_server(&f.0);
    let mut alex = join(&mut game, "Alex");
    game.day_count = 3;
    let (said, _) = guest_says(&mut game, &mut alex, "/try");
    assert_eq!(said.iter().filter(|l| l.contains("Unknown")).count(), 0, "only the mod reads its errors: {said:?}");
    assert_eq!((game.day_count, game.day_time), (3, 0.25));
    assert!(game.weather.thundering && game.gamerules.bool("keep_inventory"));
    assert!(!game.server_stopping());
    assert!(game.agents.players["Alex"].agent.session.tags.iter().any(|t| t == "seen"));
    assert!(game.mods.server.is_running("gems"));
}

/// The contract: what a mod does isn't asked about, also when its command
/// does it and whoever ran the command applies it.
#[test]
fn a_blast_of_a_mods_command_is_told_but_not_asked() {
    let f = Folder::new("boom");
    let level = "minecraft:overworld";
    let boom = json!({"op": "world.explode", "level": level, "pos": [8.5, 60.5, 8.5], "power": 3});
    f.add("boomer", &commander(&[register("boom", json!({}))], &[boom], "", ""));
    let ask = json!({"op": "events.subscribe", "events": ["before.explosion", "explosion"]});
    f.add("guard", &commander(&[ask], &[], r#"{"cancel": true}"#, ""));
    let mut game = start_test_server(&f.0);
    let _alex = join(&mut game, "Alex");
    game.world.load_test_column(glam::IVec2::ZERO, 60);
    // Each blast goes off inside the block looked at, which it breaks.
    let at = glam::IVec3::new(8, 60, 8);
    let air = Some(voxelcraft::world::block::Block::AIR);
    let heard = |game: &Game| -> Vec<String> {
        let events = game.mods.server.with_me("guard", |me| {
            let keys: Vec<String> = me.storage.keys("").map(str::to_owned).collect();
            keys.iter().map(|k| me.storage.get(k).unwrap()["event"].as_str().unwrap().to_owned()).collect()
        });
        events.unwrap()
    };
    // The guard refuses the game's own.
    let cause = voxelcraft::simulation::damage::Cause::TNT;
    game.explode(at.as_dvec3() + 0.5, 3.0, cause, false);
    assert_ne!(game.world.get_block(at), air);
    assert_eq!(heard(&game), ["before.explosion"]);
    assert_eq!(console(&mut game, "boom"), Vec::<String>::new());
    assert_eq!(game.world.get_block(at), air);
    game.poll_mods();
    assert_eq!(heard(&game), ["before.explosion", "explosion"]);
    // And it does so again afterwards.
    let next = at - glam::IVec3::Y * 8;
    game.explode(next.as_dvec3() + 0.5, 3.0, cause, false);
    assert_ne!(game.world.get_block(next), air);
}
