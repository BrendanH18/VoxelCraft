//! v1.13 Track 7: mods' commands, the commands mods run, and scores, sounds
//! and particles, in a small world with two players.

#[path = "../../../tests/fixtures/mods/commander.rs"]
mod commander;

use glam::{DVec3, IVec2};

use super::*;
use crate::agent::{PermissionLevel, unknown_command};
use crate::commands::data::CommandStorage;
use crate::commands::function::{FunctionLibrary, Functions, Schedule};
use crate::commands::{Output, PlayerRef, Reply, offline_uuid};
use crate::entity::targets::Key;
use crate::entity::{MobKind, PlayerId};
use crate::scoreboard::{DisplaySlot, Scoreboard};
use crate::session::PlayerSession;
use commander::commander;

const ALL: PermissionLevel = PermissionLevel::All;
const OPS: PermissionLevel = PermissionLevel::Gamemasters;
const FEET: DVec3 = DVec3::new(8.5, 61.0, 8.5);

/// "Ada" (the host) and "Bo", on flat ground.
struct Scene {
    world: World,
    entities: Entities,
    rules: GameRules,
    board: Scoreboard,
    functions: Functions,
    storage: CommandStorage,
    players: Vec<(&'static str, PlayerSession)>,
    outputs: Vec<Output>,
}

impl Scene {
    fn new() -> Scene {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            world.load_test_column(IVec2::new(x, z), 60);
        }
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        let guest = PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0);
        Scene {
            world,
            entities: Entities::new(7),
            rules: GameRules::default(),
            board: Scoreboard::default(),
            functions: Functions::default(),
            storage: CommandStorage::default(),
            players: vec![("Ada", host), ("Bo", guest)],
            outputs: Vec::new(),
        }
    }

    fn server<R>(&mut self, mods: &Mods, f: impl FnOnce(&mut Server) -> R) -> R {
        let players = self.players.iter_mut();
        let players = players.map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let level = LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities };
        let mut server = Server::new(players, Dimension::Overworld, vec![level], &self.rules, 7);
        (server.scoreboard, server.functions) = (Some(&mut self.board), Some(&mut self.functions));
        server.storage = Some(&mut self.storage);
        (server.mods, server.mod_view) = (mods.clone(), Some(View::default()));
        let out = f(&mut server);
        self.outputs = std::mem::take(&mut server.outputs);
        out
    }

    fn run(&mut self, mods: &Mods, player: usize, level: PermissionLevel, line: &str) -> Reply {
        self.server(mods, |server| server.run(player, level, line))
    }

    /// What Ada reads, as an operator: the feedback, then the errors.
    fn says(&mut self, mods: &Mods, line: &str) -> Vec<String> {
        let reply = self.run(mods, 0, OPS, line);
        reply.feedback.into_iter().chain(reply.errors).collect()
    }

    /// Has the puppet run an operation.
    fn op(&mut self, mods: &Mods, request: Value) -> Result<Value, String> {
        let mut view = View::default();
        self.server(mods, |server| op(mods, request, Some(Access { server, view: &mut view })))
    }

    fn cow(&mut self, x: f64) {
        self.entities.spawn(MobKind::Cow, FEET + DVec3::X * x);
    }

    /// The UUIDs of the mobs, which something asked for before.
    fn cows(&self) -> Vec<String> {
        let mobs = 0..self.entities.mobs.len();
        mobs.map(|i| self.entities.target_uuid(Key::Mob(i)).unwrap().to_string()).collect()
    }

    fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        self.board.score(holder, objective).map(|s| s.value)
    }

    /// Functions of the pack `t`.
    fn functions(&mut self, list: &[(&str, &str)]) {
        let files = list.iter().map(|(id, text)| (format!("t:{id}"), text.as_bytes().to_vec())).collect();
        self.functions = Functions::new(FunctionLibrary::from_files(files, Vec::new()), Schedule::default());
    }
}

/// A request to register `/<name>`.
fn register(name: &str, more: Value) -> Value {
    let mut request = json!({"op": "command.register", "name": name});
    for (k, v) in more.as_object().unwrap() {
        request[k] = v.clone();
    }
    request
}

/// Runs one mod, `gems`, whose `/try` answers `answer`.
fn answering(f: &Folder, answer: &str) -> Mods {
    f.code("gems", &commander(&[register("try", json!({}))], &[], answer, "")).start()
}

fn fuel(mods: &Mods, id: &str) -> u64 {
    let running = mods.0.as_ref().unwrap().running().unwrap();
    running.slots.iter().find(|s| s.me().id() == id).unwrap().fuel
}

// Commands of a mod.

#[test]
fn a_mod_gets_every_argument_as_the_contract_says() {
    let f = Folder::new("args");
    let types = [
        "literal",
        "word",
        "text",
        "int",
        "number",
        "bool",
        "choice",
        "player",
        "players",
        "entity",
        "entities",
        "pos",
        "block_pos",
        "block",
        "item",
        "greedy",
    ];
    let arg = |t: &&str| match *t {
        "choice" => json!({"type": t, "name": t, "choices": ["red", "blue"]}),
        _ => json!({"type": t, "name": t}),
    };
    let args: Vec<Value> = types.iter().map(arg).collect();
    f.code("gems", &commander(&[register("try", json!({"args": args}))], &[], "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    s.cow(2.0);
    s.cow(3.0);
    s.players[0].1.player.yaw = 0.0;
    let line = "try literal a-b \"two words\" -3 0.5 true blue Bo @a @n[type=cow] @e[type=cow,sort=nearest] \
                ~ ~1.5 ~ ~ ~-1 ~2 oak_log[axis=x] diamond_sword[custom_name='Edge'] all  the rest";
    assert_eq!(s.says(&mods, line), Vec::<String>::new());
    let cows = s.cows();
    let heard = heard(&mods, "gems");
    let [event] = heard.as_slice() else { panic!("{heard:?}") };
    let rotation = &event["rotation"];
    assert_eq!(
        *event,
        json!({
            "event": "command.called",
            "tick": 0,
            "command": "try",
            "player": offline_uuid("Ada"),
            "level": "minecraft:overworld",
            "pos": [8.5, 61.0, 8.5],
            "rotation": rotation,
            "permission": 2,
            "args": {
                "literal": true,
                "word": "a-b",
                "text": "two words",
                "int": -3,
                "number": 0.5,
                "bool": true,
                "choice": "blue",
                "player": offline_uuid("Bo"),
                "players": [offline_uuid("Ada"), offline_uuid("Bo")],
                "entity": cows[0],
                "entities": cows,
                "pos": [8.5, 62.5, 8.5],
                "block_pos": [8, 60, 10],
                "block": {"id": "minecraft:oak_log", "properties": {"axis": "x"}},
                "item": {"id": "minecraft:diamond_sword", "count": 1, "components": {"minecraft:custom_name": "Edge"}},
                "greedy": "all  the rest",
            },
        })
    );
    assert_eq!(rotation.as_array().unwrap().len(), 2);
}

#[test]
fn where_a_command_runs_is_what_execute_says() {
    let f = Folder::new("where");
    let args = json!({"args": [{"type": "pos", "name": "to", "optional": true}]});
    f.code("gems", &commander(&[register("try", args)], &[], "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    s.cow(2.0);
    assert!(s.says(&mods, "execute as @e[type=cow] positioned 1.0 70 -2.5 rotated 90 0 run try ^ ^ ^2").is_empty());
    assert!(
        s.server(&mods, |g| g.run_as_server(PermissionLevel::Owners, glam::IVec3::new(4, 61, 5), "try"))
            .errors
            .is_empty()
    );
    let heard = heard(&mods, "gems");
    let cow = &s.cows()[0];
    let (first, second) = (&heard[0], &heard[1]);
    assert_eq!((&first["entity"], first.get("player")), (&json!(cow), None));
    assert_eq!((&first["pos"], &first["rotation"]), (&json!([1.0, 70.0, -2.5]), &json!([90.0, 0.0])));
    let to: Vec<f64> = first["args"]["to"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((DVec3::new(to[0], to[1], to[2]) - DVec3::new(-1.0, 70.0, -2.5)).length() < 1e-6, "{to:?}");
    // The console is nobody, and an argument left out isn't there.
    assert_eq!((second.get("entity"), second.get("player")), (None, None));
    assert_eq!((&second["pos"], &second["permission"]), (&json!([4.0, 61.0, 5.0]), &json!(4)));
    assert_eq!(second["args"], json!({}));
}

#[test]
fn an_answer_is_the_commands_result() {
    let long = format!("{{\"error\":\"{}\"}}", "é".repeat(1500));
    let cut = "é".repeat(limits::COMMAND_ERROR_CHARS);
    // The answer, what the caller reads, and the number to store.
    let cases: &[(&str, &[&str], i32)] = &[
        ("", &[], 1),
        ("null", &[], 1),
        ("{}", &[], 1),
        (r#"{"result": 7}"#, &[], 7),
        (r#"{"result": 7.0, "feedback": "Healed"}"#, &["Healed"], 7),
        (r#"{"result": -2147483648}"#, &[], i32::MIN),
        (r#"{"result": 0, "feedback": null, "error": null}"#, &[], 0),
        (r#"{"feedback": {"text": "Healed ", "color": "red", "extra": [{"selector": "@s"}]}}"#, &["Healed Ada"], 1),
        (r#"{"feedback": ["a", {"text": "b"}], "else": 1}"#, &["ab"], 1),
        (r#"{"error": "No heart"}"#, &["No heart"], 0),
        (r#"{"error": "No", "result": 5, "feedback": "Yes"}"#, &["No"], 0),
        (&long, &[&cut], 0),
        ("[1]", &["The mod gems answered /try with something other than an object"], 0),
        ("\"x\"", &["The mod gems answered /try with something other than an object"], 0),
        (r#"{"result": 1.5}"#, &["The mod gems answered /try with a \"result\" that isn't a whole number"], 0),
        (r#"{"result": "1"}"#, &["The mod gems answered /try with a \"result\" that isn't a whole number"], 0),
        (r#"{"result": 3e9}"#, &["The mod gems answered /try with a \"result\" that isn't a whole number"], 0),
        (r#"{"error": 3}"#, &["The mod gems answered /try with an \"error\" that isn't text"], 0),
    ];
    for (answer, reads, stored) in cases {
        let f = Folder::new("answers");
        let mods = answering(&f, answer);
        let mut s = Scene::new();
        s.says(&mods, "scoreboard objectives add n dummy");
        assert_eq!(s.says(&mods, "try"), *reads, "{answer}");
        assert_eq!(s.says(&mods, "execute store result score x n run try"), *reads, "{answer}");
        assert_eq!(s.score("x", "n"), Some(*stored), "{answer}");
        // A command that ends without an error is a success, whatever its number.
        s.says(&mods, "execute store success score x n run try");
        assert_eq!(s.score("x", "n"), Some(i32::from(*stored != 0 || *answer == cases[6].0)), "{answer}");
        assert!(mods.is_running("gems"), "a wrong answer isn't the end of a mod");
    }
    // Feedback that isn't text, or is too much of it.
    for bad in [json!({"nothing": 1}), json!({"text": "x", "color": 5}), json!("x".repeat(17 << 10))] {
        let f = Folder::new("answers");
        // It is longer than the fixture's own room for an answer.
        let answer = json!({"feedback": bad}).to_string();
        let mods = answering(&f, &answer);
        let says = Scene::new().says(&mods, "try");
        assert!(matches!(&*says, [one] if one.starts_with("The mod gems answered /try with")), "{says:?}");
        assert!(mods.is_running("gems"));
    }
}

#[test]
fn a_handler_that_fails_stops_its_mod_and_only_that() {
    for (then, why) in [
        ("(loop $l (br $l))", "ran out of fuel"),
        ("(unreachable)", "it crashed"),
        ("(call $answer (i32.const 0) (i32.const 1))", "its answer wasn't valid JSON"),
        ("(drop (i32.load (i32.const -4)))", "it crashed: "),
    ] {
        let f = Folder::new("fails");
        f.code("aaa", &commander(&[register("try", json!({}))], &[], "", then));
        f.code("bbb", &commander(&[register("try", json!({}))], &[], r#"{"result": 2, "feedback": "I am here"}"#, ""));
        let mods = f.start();
        let mut s = Scene::new();
        s.says(&mods, "scoreboard objectives add n dummy");
        // The one who runs it reads why, and the function goes on.
        s.functions(&[("f", "aaa:try\nscoreboard players add after n 1")]);
        let says = s.says(&mods, "try");
        assert!(
            matches!(&*says, [one] if one.starts_with("The mod aaa was stopped: ") && one.contains(why)),
            "{says:?}"
        );
        assert!(!mods.is_running("aaa") && mods.is_running("bbb"));
        // The next mod's takes the name; the long one is gone.
        assert_eq!(s.says(&mods, "try"), ["I am here"]);
        assert_eq!(s.says(&mods, "aaa:try")[0], "Unknown or incomplete command. See below for error");
        // What was parsed before says so.
        // (A function's errors are silent, as in Java.)
        assert_eq!(s.says(&mods, "function t:f"), ["Running function t:f"]);
        assert_eq!(s.score("after", "n"), Some(1));
        let stopped = mods.take_stopped();
        assert_eq!(stopped.iter().map(|m| &*m.id).collect::<Vec<_>>(), ["aaa"]);
    }
}

#[test]
fn a_mod_with_too_little_fuel_isnt_called_and_isnt_stopped() {
    let count = "(global.set $count (i32.const 0))
        (loop $l (global.set $count (i32.add (global.get $count) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $count) (i32.const 4000000))))";
    let f = Folder::new("busy");
    f.code("gems", &commander(&[register("try", json!({}))], &[], "", count));
    let mods = f.start();
    let mut s = Scene::new();
    let mut ran = 0;
    let says = loop {
        let says = s.says(&mods, "try");
        if !says.is_empty() {
            break says;
        }
        ran += 1;
        assert!(ran < 10);
    };
    assert!(ran >= 1);
    assert_eq!(says, ["The mod gems is too busy; try again soon"]);
    // A function can't wear it out either.
    s.functions(&[("f", &"try\n".repeat(200))]);
    s.says(&mods, "function t:f");
    assert!(mods.is_running("gems"));
    for _ in 0..10 {
        mods.begin_tick();
    }
    assert_eq!(s.says(&mods, "try"), Vec::<String>::new());
}

#[test]
fn a_permission_level_hides_a_command_as_the_games_own() {
    let f = Folder::new("levels");
    let init: Vec<Value> = (0..=4).map(|n| register(&format!("at{n}"), json!({"permission": n}))).collect();
    let who = json!({"args": [{"type": "entities", "name": "who"}]});
    f.code("gems", &commander(&[&init[..], &[register("who", who)]].concat(), &[], "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    for has in 0..=4u8 {
        for needs in 0..=4u8 {
            for line in [format!("at{needs}"), format!("gems:at{needs}")] {
                let reply = s.run(&mods, 1, PermissionLevel::from_number(has), &line);
                let wanted = if has >= needs { Vec::new() } else { unknown_command(&line).to_vec() };
                assert_eq!(reply.errors, wanted, "{has} runs {line}");
                assert!(reply.feedback.is_empty());
            }
        }
    }
    // Inside another command too: `execute` itself needs level 2.
    assert_eq!(s.run(&mods, 1, OPS, "execute run at3").errors, unknown_command("execute run at3"));
    // Selectors are for operators, names for everyone.
    assert_eq!(s.run(&mods, 1, ALL, "who @a").errors, ["Selector not allowed"]);
    assert_eq!(s.run(&mods, 1, ALL, "who Ada").errors, Vec::<String>::new());
    assert_eq!(s.run(&mods, 1, OPS, "who @a").errors, Vec::<String>::new());
}

#[test]
fn an_argument_that_finds_nobody_fails_before_the_mod_is_called() {
    let f = Folder::new("nobody");
    let arg = |t: &str| json!({"args": [{"type": t, "name": "who"}]});
    let kinds = ["player", "players", "entity", "entities"];
    let init: Vec<Value> = kinds.iter().map(|k| register(&format!("find_{k}"), arg(k))).collect();
    f.code("gems", &commander(&init, &[], "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    assert_eq!(s.says(&mods, "find_player Nobody"), ["No player was found"]);
    assert_eq!(s.says(&mods, "find_players @a[distance=900..]"), ["No player was found"]);
    assert_eq!(s.says(&mods, "find_entity @e[type=pig,limit=1]"), ["No entity was found"]);
    assert_eq!(s.says(&mods, "find_entities @e[type=pig]"), ["No entity was found"]);
    assert_eq!(heard(&mods, "gems"), Vec::<Value>::new());
}

#[test]
fn hostile_registrations_are_refused_and_do_nothing() {
    let f = Folder::new("hostile");
    f.code("puppet", &puppet());
    let mods = f.start();
    let word = |name: &str| json!({"type": "word", "name": name});
    let refused = [
        (json!({}), "\"name\""),
        (json!({"name": ""}), "\"name\" must be"),
        (json!({"name": 5}), "\"name\""),
        (json!({"name": "/heal"}), "\"name\" must be"),
        (json!({"name": "a:heal"}), "\"name\" must be"),
        (json!({"name": "Heal"}), "\"name\" must be"),
        (json!({"name": "a b"}), "\"name\" must be"),
        (json!({"name": "1up"}), "\"name\" must be"),
        (json!({"name": "é"}), "\"name\" must be"),
        (json!({"name": "a\u{0}"}), "\"name\" must be"),
        (json!({"name": "a".repeat(33)}), "\"name\" must be"),
        (json!({"name": "a", "description": "x".repeat(257)}), "\"description\""),
        (json!({"name": "a", "description": "two\nlines"}), "\"description\""),
        (json!({"name": "a", "permission": 5}), "\"permission\""),
        (json!({"name": "a", "permission": -1}), "\"permission\""),
        (json!({"name": "a", "args": {}}), "\"args\""),
        (json!({"name": "a", "args": [], "forms": []}), "not both"),
        (json!({"name": "a", "forms": []}), "\"forms\" must have 1 to 32"),
        (json!({"name": "a", "forms": vec![json!([]); 33]}), "\"forms\" must have 1 to 32"),
        (json!({"name": "a", "forms": [word("x")]}), "\"forms[0]\" must be a list"),
        (json!({"name": "a", "forms": [[], [word("x"), 5]]}), "\"forms[1][1]\""),
        (json!({"name": "a", "args": (0..17).map(|i| word(&format!("w{i}"))).collect::<Vec<_>>()}), "16 arguments"),
        (json!({"name": "a", "args": [{"type": "greedy", "name": "x"}, word("y")]}), "greedy"),
        (
            json!({"name": "a", "forms": (0..2).map(|i| json!([{"type": "choice", "name": "c", "choices":
                (0..600).map(|n| format!("{i}-{n}")).collect::<Vec<_>>()}])).collect::<Vec<_>>()}),
            "1024 choices",
        ),
    ];
    for (request, says) in refused {
        let mut request = request;
        request["op"] = json!("command.register");
        let error = op(&mods, request.clone(), None).unwrap_err();
        assert!(error.contains(says), "{request}: {error}");
        assert!(!crate::commands::modded::any(), "{request}");
    }
    // As many as there can be, and no more.
    let mut names = 0;
    for i in 0..limits::COMMANDS {
        names += op(&mods, register(&format!("c{i}"), json!({})), None).unwrap()["names"].as_array().unwrap().len();
        mods.refill();
    }
    assert_eq!(names, 2 * limits::COMMANDS);
    let error = op(&mods, register("more", json!({})), None).unwrap_err();
    assert_eq!(error, "a mod can have 128 commands");
    assert_eq!(op(&mods, register("give", json!({})), None).unwrap_err(), error);
    mods.stop("puppet", "enough");
    assert!(!crate::commands::modded::any());
}

#[test]
fn the_reply_says_what_the_command_is_called() {
    let f = Folder::new("names");
    f.code("aaa", &commander(&[register("heal", json!({}))], &[], "", "")).code("puppet", &puppet());
    let mods = f.start();
    let names = |name: &str| op(&mods, register(name, json!({})), None).map(|v| v["names"].clone());
    assert_eq!(names("fly_up"), Ok(json!(["fly_up", "puppet:fly_up"])));
    assert_eq!(names("heal"), Ok(json!(["puppet:heal"])), "another mod's");
    assert_eq!(names("give"), Ok(json!(["puppet:give"])), "the game's");
    assert_eq!(names("heal"), Err("the command \"heal\" is registered already".into()));
}

// Commands a mod runs.

#[test]
fn a_mod_runs_the_games_commands_and_reads_what_they_say() {
    let f = Folder::new("run");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    s.cow(2.0);
    let run = |s: &mut Scene, line: &str| s.op(&mods, json!({"op": "command.run", "command": line})).unwrap();
    assert_eq!(
        run(&mut s, "scoreboard objectives add n dummy"),
        json!({"result": 1, "feedback": ["Created new objective [n]"], "errors": []})
    );
    assert_eq!(
        run(&mut s, "/scoreboard players set Ada n 5"),
        json!({"result": 5, "feedback": ["Set [n] for Ada to 5"], "errors": []})
    );
    assert_eq!(run(&mut s, "execute if entity @a")["result"], 2);
    let failed = run(&mut s, "kill @e[type=pig]");
    assert_eq!(failed, json!({"result": 0, "feedback": [], "errors": ["No entity was found"]}));
    let wrong = run(&mut s, "give Ada nothing_like_it");
    assert_eq!(wrong["errors"][0], "Unknown item 'minecraft:nothing_like_it'");
    assert!(wrong["errors"][1].as_str().unwrap().ends_with("<--[HERE]"));
    // The number `/execute store` would have, of functions and branches too.
    s.functions(&[("f", "kill @e[type=pig]\nscoreboard players add Ada n 1\nreturn 9"), ("none", "say hi")]);
    let ran = json!({"result": 9, "feedback": ["Running function t:f", "Function t:f returned 9"], "errors": []});
    assert_eq!(run(&mut s, "function t:f"), ran);
    assert_eq!(s.score("Ada", "n"), Some(6));
    assert_eq!(run(&mut s, "function t:none")["result"], 0);
    assert_eq!(run(&mut s, "execute as @a run function t:f")["result"], 9);
    assert_eq!(run(&mut s, "return run function t:f")["result"], 9);
    assert_eq!(run(&mut s, "execute as @a run scoreboard players add @s n 2")["result"], 2, "Bo's, the last");
    assert_eq!(run(&mut s, "execute as @e[type=pig] run list")["result"], 0);
    // Nobody else hears of it.
    s.players[0].1.operator = true;
    run(&mut s, "scoreboard players set Ada n 1");
    assert_eq!(s.outputs, []);
    // What a command removes is gone afterwards.
    assert_eq!(run(&mut s, "kill @e[type=cow]")["result"], 1);
    for bad in [
        json!({"op": "command.run"}),
        json!({"op": "command.run", "command": "a\nb"}),
        json!({"op": "command.run", "command": "x".repeat(32_501)}),
        json!({"op": "command.run", "command": "list", "as": "nobody"}),
        json!({"op": "command.run", "command": "list", "at": 5}),
        json!({"op": "command.run", "command": "list", "at": {"pos": [0, 0]}}),
        json!({"op": "command.run", "command": "list", "at": {"pos": [0, 1e300, 0]}}),
        json!({"op": "command.run", "command": "list", "at": {"level": "minecraft:moon"}}),
        json!({"op": "command.run", "command": "list", "at": {"rotation": [0, "a"]}}),
    ] {
        assert!(s.op(&mods, bad.clone()).is_err(), "{bad}");
    }
    assert_eq!(run(&mut s, ""), json!({"result": 0, "feedback": [], "errors": unknown("")}));
    // Without a game there is nothing to run it in.
    assert!(op(&mods, json!({"op": "command.run", "command": "list"}), None).is_err());
}

fn unknown(line: &str) -> Vec<String> {
    vec!["Unknown or incomplete command. See below for error".into(), format!("{line}<--[HERE]")]
}

#[test]
fn a_mod_runs_a_command_as_someone_and_somewhere() {
    let f = Folder::new("as");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    s.cow(2.0);
    let cow = s.server(&mods, |g| values::target_uuid(g, crate::commands::Target::Entity(0, Key::Mob(0))).unwrap());
    let mut run = |line: &str, more: Value| {
        let mut request = json!({"op": "command.run", "command": line});
        for (k, v) in more.as_object().unwrap() {
            request[k] = v.clone();
        }
        let ran = s.op(&mods, request).unwrap();
        assert_eq!(ran["errors"], json!([]), "{line}");
        ran["result"].clone()
    };
    let bo = offline_uuid("Bo");
    assert_eq!(run("execute if entity @s[name=Bo]", json!({"as": bo})), 1);
    assert_eq!(run("execute if entity @s[type=cow]", json!({"as": cow})), 1);
    // At its entity unless told where, and at the world spawn without one.
    assert_eq!(run("execute if entity @a[distance=..1,name=Bo]", json!({"as": bo})), 1);
    let near = json!({"at": {"pos": FEET.to_array(), "level": "minecraft:overworld", "rotation": [90, 0]}});
    assert_eq!(run("execute if entity @a[distance=..1,name=Ada]", near.clone()), 1);
    assert_eq!(run("execute positioned ^ ^ ^4 if entity @a[distance=3.9..4.1,name=Ada]", near), 1);
}

#[test]
fn a_servers_own_commands_cant_be_reached() {
    let f = Folder::new("operator");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    let lines = [
        "op Bo",
        "deop Bo",
        "ban Bo",
        "ban-ip 127.0.0.1",
        "banlist",
        "pardon Bo",
        "pardon-ip 127.0.0.1",
        "kick Bo",
        "whitelist off",
        "stop",
        "save-all",
        "save-on",
        "save-off",
        "publish",
        "setidletimeout 0",
        "transfer a",
        "debug start",
        "perf start",
        "jfr start",
        "help",
        "splitscreen join",
        "observe",
    ];
    for line in lines {
        for line in [line.to_owned(), format!("execute as @a run {line}"), format!("return run {line}")] {
            let ran = s.op(&mods, json!({"op": "command.run", "command": line, "as": offline_uuid("Ada")})).unwrap();
            assert_eq!(ran["result"], 0, "{line}");
            assert_eq!(ran["errors"][0], unknown("")[0], "{line}: {ran}");
        }
        // Nor can a function hold one.
        let library = FunctionLibrary::from_files(vec![("t:f".into(), line.as_bytes().to_vec())], Vec::new());
        assert_eq!(library.errors.len(), 1, "{line}");
    }
    assert_eq!(s.outputs, []);
    // Nor what writes files for the host.
    let ran = s.op(&mods, json!({"op": "command.run", "command": "datapack create x \"y\""})).unwrap();
    assert_eq!(ran["result"], 0, "{ran}");
}

#[test]
fn a_mods_command_inside_a_running_mod_is_a_clear_error() {
    let f = Folder::new("inside");
    let run = |line: &str| json!({"op": "command.run", "command": line});
    let lines = [run("try"), run("other:it"), run("function t:f"), run("execute as @a run try")];
    f.code("gems", &commander(&[register("try", json!({}))], &lines, r#"{"feedback": "done"}"#, ""));
    f.code("other", &commander(&[register("it", json!({}))], &[], "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    s.functions(&[("f", "try\nother:it\nscoreboard players add on n 1")]);
    s.says(&mods, "scoreboard objectives add n dummy");
    assert_eq!(s.says(&mods, "try"), ["done"]);
    let heard = heard(&mods, "gems");
    let no = "A mod's command can't run while a mod is running";
    assert_eq!(heard.len(), 5);
    for reply in &heard[1..3] {
        assert_eq!(*reply, json!({"ok": {"result": 0, "feedback": [], "errors": [no]}}));
    }
    // In a function it is as silent as any error there, and the rest runs.
    assert_eq!(heard[3], json!({"ok": {"result": 0, "feedback": ["Running function t:f"], "errors": []}}));
    assert_eq!(s.score("on", "n"), Some(1));
    // `/execute` drops the errors of its branches once it forks.
    assert_eq!(heard[4], json!({"ok": {"result": 0, "feedback": [], "errors": []}}));
    assert!(mods.is_running("gems") && mods.is_running("other"));
    assert!(super::heard(&mods, "other").is_empty());
}

#[test]
fn recursion_through_functions_ends() {
    let f = Folder::new("recursion");
    let run = json!({"op": "command.run", "command": "function t:deep"});
    f.code("gems", &commander(&[register("try", json!({}))], &[run], "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    s.says(&mods, "scoreboard objectives add n dummy");
    // `/try` calls the mod, which runs the function, which has `/try`.
    s.functions(&[("deep", "scoreboard players add deep n 1\ntry"), ("wide", "try\nfunction t:wide")]);
    s.says(&mods, "try");
    assert_eq!(s.score("deep", "n"), Some(1));
    // A function that calls the mod and itself ends with the game's limit,
    // or with the mod's fuel.
    s.says(&mods, "function t:wide");
    assert!(mods.is_running("gems"));
    assert!(s.score("deep", "n").unwrap() > 1);
}

#[test]
fn what_a_handler_removes_doesnt_trip_the_command_that_called_it() {
    let f = Folder::new("removes");
    let run = |line: &str| json!({"op": "command.run", "command": line});
    let lines =
        [run("tp @e[type=cow,limit=1,sort=furthest] ~ -200 ~"), run("kill @e[type=cow]"), run("kill @e[type=!player]")];
    f.code("gems", &commander(&[register("try", json!({}))], &lines, "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    s.says(&mods, "scoreboard objectives add n dummy");
    for x in 0..6 {
        s.cow(f64::from(x));
    }
    // Every cow is a source, and the first one's command takes them all.
    s.says(&mods, "execute as @e[type=cow] at @s run try");
    let first = heard(&mods, "gems");
    assert_eq!(first[0]["event"], "command.called");
    s.says(&mods, "execute as @e[type=cow] store result score @s n run data get entity @s Pos[0]");
    assert_eq!(s.says(&mods, "execute if entity @e[type=cow,nbt={OnGround:5b}]"), ["Test failed"]);
    let alive = s.entities.mobs.iter().filter(|m| m.alive()).count();
    assert_eq!(alive, 0);
}

#[test]
fn a_mod_can_use_the_uuids_its_selectors_give_for_objects() {
    let f = Folder::new("object-selectors");
    let args = json!({"args": [{"name": "objects", "type": "entities"}]});
    f.code("gems", &commander(&[register("try", args)], &[], "", "")).code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    // Cover every list of passing objects, including ones a crosshair skips.
    let kinds = [
        "falling_block",
        "fireball",
        "shulker_bullet",
        "snowball",
        "ender_dragon",
        "ender_pearl",
        "eye_of_ender",
        "splash_potion",
        "lingering_potion",
        "firework_rocket",
        "wither_skull",
        "dragon_fireball",
        "evoker_fangs",
        "area_effect_cloud",
        "ominous_item_spawner",
        "lightning_bolt",
        "leash_knot",
    ];
    for kind in kinds {
        let item = if kind == "ominous_item_spawner" { ",item:{id:'minecraft:bread'}" } else { "" };
        let line = format!("summon {kind} ~ ~ ~ {{Tags:[object]{item}}}");
        let reply = s.run(&mods, 0, OPS, &line);
        assert!(reply.errors.is_empty(), "{line}: {reply:?}");
    }
    let line = "try @e[tag=object]";
    assert_eq!(s.run(&mods, 1, ALL, line).errors, ["Selector not allowed"]);
    assert!(heard(&mods, "gems").is_empty());
    assert!(s.run(&mods, 1, OPS, line).errors.is_empty());
    let events = heard(&mods, "gems");
    let ids = events[0]["args"]["objects"].as_array().unwrap();
    assert_eq!(ids.len(), kinds.len());
    let find = json!({"op": "entity.find", "level": "minecraft:overworld", "type": kinds, "tag": "object"});
    let found = s.op(&mods, find).unwrap();
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), ids.len());
    for id in ids {
        let record = s.op(&mods, json!({"op": "entity.get", "entity": id})).unwrap();
        assert_eq!(&record["uuid"], id);
        assert!(found.contains(&record), "{record}");
        let run = json!({"op": "command.run", "as": id, "command": "tag @s add seen"});
        assert_eq!(s.op(&mods, run).unwrap()["result"], 1, "{record}");
    }
    let seen = s.op(&mods, json!({"op": "entity.find", "level": "minecraft:overworld", "tag": "seen"})).unwrap();
    assert_eq!(seen.as_array().unwrap().len(), kinds.len());
}

#[test]
fn a_reused_uuid_finds_only_the_replacement_during_a_mod_command() {
    let id = "0da1ea06-d093-4da1-a1e6-e4154cf21424";
    let line = format!("summon falling_block 8 70 8 {{UUID:'{id}'}}");
    let run = [
        json!({"op": "entity.remove", "entity": id}),
        json!({"op": "entity.get", "entity": id}),
        json!({"op": "command.run", "command": line}),
        json!({"op": "entity.tag", "entity": id, "tag": "new"}),
        json!({"op": "entity.find", "level": "minecraft:overworld", "type": "falling_block"}),
    ];
    let f = Folder::new("object-reuse");
    f.code("gems", &commander(&[register("try", json!({}))], &run, "", ""));
    let mods = f.start();
    let mut s = Scene::new();
    assert!(s.run(&mods, 0, OPS, &line).errors.is_empty());
    assert!(s.says(&mods, "execute as @e[type=falling_block] run try").is_empty());
    let heard = heard(&mods, "gems");
    assert_eq!(heard[0]["entity"], id);
    assert_eq!(heard[1], json!({"ok": null}));
    assert!(heard[2]["error"].as_str().unwrap().contains("no loaded entity has that UUID"));
    assert_eq!(heard[3]["ok"]["result"], 1);
    assert_eq!(heard[4]["ok"], true);
    let found = heard[5]["ok"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["uuid"], id);
    assert_eq!(found[0]["tags"], json!(["new"]));
    assert_eq!(s.world.falling_blocks().len(), 1);
}

#[test]
fn what_a_handler_removed_is_gone_for_it_at_once() {
    let mut s = Scene::new();
    s.cow(2.0);
    s.cow(3.0);
    s.says(&Mods::none(), "scoreboard objectives add n dummy");
    s.says(&Mods::none(), "scoreboard players set @e[type=cow] n 1");
    let cows = s.cows();
    let level = "minecraft:overworld";
    let run = [
        json!({"op": "entity.remove", "entity": cows[0]}),
        json!({"op": "entity.get", "entity": cows[0]}),
        json!({"op": "entity.find", "level": level, "type": "cow"}),
        json!({"op": "world.raycast", "level": level, "from": [8.5, 61.5, 8.5], "direction": [1, 0, 0],
               "distance": 8, "entities": true, "ignore": [offline_uuid("Ada"), offline_uuid("Bo")]}),
    ];
    let f = Folder::new("removed");
    f.code("gems", &commander(&[register("try", json!({}))], &run, "", ""));
    let mods = f.start();
    // The command holds both cows by their place, so none is taken out yet.
    assert_eq!(s.says(&mods, "execute as @e[type=cow,sort=furthest] run try"), Vec::<String>::new());
    let heard = heard(&mods, "gems");
    assert_eq!(heard[0]["entity"], cows[1], "{heard:?}");
    assert_eq!(heard[1], json!({"ok": null}));
    assert!(heard[2]["error"].as_str().unwrap().contains("no loaded entity has that UUID"), "{}", heard[2]);
    let found = heard[3]["ok"].as_array().unwrap();
    assert_eq!(found.iter().map(|e| &e["uuid"]).collect::<Vec<_>>(), [&cows[1]]);
    assert_eq!(heard[4]["ok"]["entity"], cows[1], "{}", heard[4]);
    assert_eq!(s.entities.mobs.len(), 1);
    assert_eq!(s.cows(), [cows[1].clone()]);
}

/// The SDK's types are made from the contract, so its examples have to be
/// right: each request in these sections works and is answered with what
/// follows it, or something of the same form.
#[test]
fn the_contracts_examples_work() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/mods.md")).unwrap();
    // Its people are the scene's.
    let text = text.replace(&offline_uuid("Notch"), &offline_uuid("Ada")).replace("Alex", "Ada");
    let start = text.find("\n## Commands\n").unwrap();
    let sections = &text[start..text.find("\n## Custom blocks and items\n").unwrap()];
    let examples: Vec<Value> = sections
        .split("```json\n")
        .skip(1)
        .flat_map(|block| {
            let json = block.split("```").next().unwrap();
            serde_json::Deserializer::from_str(json).into_iter().map(|v| v.unwrap()).collect::<Vec<Value>>()
        })
        .collect();
    let f = Folder::new("examples");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    s.says(&mods, "scoreboard objectives add gems dummy");
    // The names of what an object has, all the way down.
    fn form(v: &Value) -> Value {
        match v {
            Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), form(v))).collect(),
            Value::Array(a) => a.first().map_or(json!([]), |v| json!([form(v)])),
            Value::String(_) => json!(""),
            Value::Number(_) => json!(0),
            other => other.clone(),
        }
    }
    let (mut ran, mut answered) = (0, 0);
    for (i, request) in examples.iter().enumerate().filter(|(_, v)| v["op"].is_string()) {
        if request["action"] == "create" {
            s.says(&mods, "scoreboard objectives remove gems");
        }
        mods.refill();
        let reply = s.op(&mods, request.clone()).unwrap_or_else(|e| panic!("{request}: {e}"));
        ran += 1;
        let Some(wanted) = examples.get(i + 1).and_then(|v| v.get("ok")) else { continue };
        answered += 1;
        // Its level isn't in this scene.
        if request["op"] != "command.run" {
            assert_eq!(form(&reply), form(wanted), "{request}");
        }
    }
    assert!(ran >= 10 && answered >= 9, "{ran} ran, {answered} were answered");
    // With its own `/heal`.
    drop(mods);
    // An answer, and events with the fields that are sent.
    let of = |name: &str| examples.iter().find(|v| v["event"] == name).unwrap();
    let f = Folder::new("examples-called");
    let heal = examples.iter().find(|v| v["name"] == "heal").unwrap();
    let answer = examples.iter().find(|v| v.get("feedback").is_some_and(Value::is_object)).unwrap();
    f.code("gems", &commander(std::slice::from_ref(heal), &[], &answer.to_string(), ""));
    let mods = f.start();
    assert_eq!(s.says(&mods, "heal Ada 4"), ["Healed 1 player"]);
    assert_eq!(form(&heard(&mods, "gems")[0]), form(of("command.called")));
    assert_eq!(of("before.command").as_object().unwrap().len(), 6);
}

#[test]
fn objects_count_toward_scan_fuel_uuid_fuel_and_the_level_limit() {
    let f = Folder::new("object-fuel");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    // Keep the request and reply identical, even in the full level.
    let costs = |s: &mut Scene| {
        let mut cost = |request| {
            mods.refill();
            s.op(&mods, request).unwrap();
            limits::TICK_FUEL - fuel(&mods, "puppet")
        };
        let get = cost(json!({"op": "entity.get", "entity": offline_uuid("Ada")}));
        let find = cost(json!({"op": "entity.find", "level": "minecraft:overworld", "tag": "missing"}));
        (get, find)
    };
    let before = costs(&mut s);
    let kinds = ["fireball", "splash_potion", "area_effect_cloud"];
    for kind in kinds {
        assert!(s.run(&mods, 0, OPS, &format!("summon {kind}")).errors.is_empty());
    }
    for _ in kinds.len()..limits::ENTITIES {
        s.world.summon_falling(FEET, Block::SAND);
    }
    let after = costs(&mut s);
    assert_eq!(after.0 - before.0, limits::ENTITIES as u64 * limits::LOOK_FUEL);
    assert_eq!(after.1 - before.1, limits::ENTITIES as u64 * limits::SCAN_FUEL);
    let summon = json!({"op": "entity.summon", "level": "minecraft:overworld", "pos": FEET.to_array(), "type": "cow"});
    assert!(s.op(&mods, summon).unwrap_err().contains("can add no more"));
}

#[test]
fn a_mod_pays_for_what_its_commands_do() {
    let f = Folder::new("pays");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    let cost = |s: &mut Scene, line: &str| {
        for _ in 0..10 {
            mods.refill();
        }
        let before = fuel(&mods, "puppet");
        s.op(&mods, json!({"op": "command.run", "command": line})).unwrap();
        before - fuel(&mods, "puppet")
    };
    let little = cost(&mut s, "scoreboard objectives list");
    let small = cost(&mut s, "fill 0 70 0 3 73 3 stone");
    let large = cost(&mut s, "fill 0 80 0 15 83 15 stone");
    assert!(little < 200_000, "{little}");
    // 64 and 1024 blocks.
    assert!(small > little + 64 * 16 * limits::COMMAND_WORK_FUEL / 2, "{small}");
    assert!(large > 8 * (small - little), "{large} for sixteen times {small}");
    // Each line of a function costs.
    s.functions(&[("f", &"scoreboard objectives list\n".repeat(100))]);
    assert!(cost(&mut s, "function t:f") > 100 * limits::COMMAND_FUEL);
}

#[test]
fn a_mod_pays_for_the_work_the_commands_dont_count() {
    let f = Folder::new("pays-more");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    for i in 0..60 {
        s.cow(f64::from(i % 10) * 0.5);
    }
    let cost = |s: &mut Scene, line: &str| {
        (0..10).for_each(|_| mods.refill());
        let before = fuel(&mods, "puppet");
        let reply = s.op(&mods, json!({"op": "command.run", "command": line})).unwrap();
        assert!(!reply["errors"].to_string().contains("too much"), "{line}: {reply}");
        before - fuel(&mods, "puppet")
    };
    s.functions(&[("macro", &"$scoreboard objectives add $(a) dummy\n".repeat(50)), ("plain", "say hello")]);
    // Each does much more than the one before it.
    for (little, much) in [
        ("setblock 3 75 3 stone", "setblock 3 75 3 glowstone"),
        ("execute if entity @e[type=cow]", "execute if entity @e[type=cow,nbt={OnGround:5b}]"),
        ("tellraw Ada \"cows\"", "tellraw Ada {\"selector\":\"@e[type=cow]\"}"),
        ("give Ada stone", "give @a stone"),
        ("recipe give Ada minecraft:stone_bricks", "recipe give Ada *"),
        ("xp add Ada 1", "summon cow 8 61 8 {Health:5f}"),
        ("spreadplayers 8 8 0 8 false Ada", "spreadplayers 8 8 1 30 false @e[type=cow]"),
        ("function t:plain", "function t:macro {a:1}"),
        ("xp add Ada 1", "place feature minecraft:oak 5 61 5"),
        ("place feature minecraft:oak 5 61 5", "locate biome minecraft:plains"),
    ] {
        let (a, b) = (cost(&mut s, little), cost(&mut s, much));
        assert!(b > a + a / 6, "{little} is {a}, {much} is {b}");
    }
    // Three searches took seconds, which no fuel paid for, until v1.14.
    for name in ["ancient_city", "trail_ruins", "trial_chambers"] {
        (0..10).for_each(|_| mods.refill());
        let line = format!("locate structure {name}");
        let reply = s.op(&mods, json!({"op": "command.run", "command": line})).unwrap();
        assert_eq!(reply["errors"], json!([]), "{name}");
        assert!(reply["feedback"].to_string().contains(&format!("The nearest minecraft:{name} is at")), "{reply}");
    }
}

/// What a mod's commands leave in the world is bounded; what others do isn't.
#[test]
fn a_mods_commands_dont_fill_the_world() {
    let f = Folder::new("fills");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    let run = |s: &mut Scene, line: &str| {
        (0..10).for_each(|_| mods.refill());
        let mut reply = s.op(&mods, json!({"op": "command.run", "command": line})).unwrap();
        (reply["result"].as_i64().unwrap(), reply["errors"].take())
    };

    // Storage: the same large list under one name after another.
    s.says(&mods, "data merge storage t:s {a:[1,2,3,4,5,6,7,8]}");
    (0..12).for_each(|_| drop(s.says(&mods, "data modify storage t:s a append from storage t:s a[]")));
    let copy = |i: usize| format!("data modify storage t:s{i} a set from storage t:s a");
    let mut names = 0;
    let full = loop {
        match run(&mut s, &copy(names)) {
            (0, errors) => break errors,
            _ => names += 1,
        }
        assert!(names < 100);
    };
    assert_eq!(full, json!([format!("Command storage is too full for a mod to add to t:s{names}")]));
    // Each weighs 32,768, and the first was there before.
    assert_eq!(names, 6);
    assert_eq!(run(&mut s, "data modify storage t:s0 b set value 1").1, json!([]), "there is a little room");
    assert_eq!(run(&mut s, "data remove storage t:s0 a").1, json!([]), "it may take away");
    assert_eq!(run(&mut s, &copy(names)).1, json!([]));
    assert_eq!(s.says(&mods, &copy(0)).len(), 1, "a player may");
    assert!(s.storage.weight() > limits::COMMAND_STORAGE_WEIGHT);

    // Scores: a world keeps 65,536 when it is loaded.
    s.says(&mods, "scoreboard objectives add n dummy");
    s.server(&mods, |g| (0..limits::SCORE_HOLDERS).for_each(|i| g.board_mut().set(&format!("h{i}"), "n", 1, None)));
    let no = json!(["The scoreboard has too many scores for a mod to add one"]);
    assert_eq!(run(&mut s, "scoreboard players set new n 1"), (0, no.clone()));
    assert_eq!(run(&mut s, "scoreboard players set h7 n 5"), (5, json!([])));
    assert_eq!(run(&mut s, "execute store result score new n run list").1, no);
    for name in ["o", "p", "q"] {
        s.says(&mods, &format!("scoreboard objectives add {name} dummy"));
        s.server(&mods, |g| (0..16_000).for_each(|i| g.board_mut().set(&format!("h{i}"), name, 1, None)));
    }
    s.says(&mods, "scoreboard objectives add r dummy");
    assert_eq!(run(&mut s, "scoreboard players set h7 r 1"), (1, json!([])), "it has a score, and there is room");
    assert_eq!(run(&mut s, "scoreboard players set * r 1"), (0, no.clone()));
    assert_eq!(s.score("h9", "r"), None);
    // The scoreboard's names are too many to look for a player's UUID in.
    let asked = s.op(&mods, json!({"op": "score.get", "objective": "n", "holder": offline_uuid("h9")}));
    assert!(asked.as_ref().is_err_and(|e| e.contains("give the name")), "{asked:?}");
    assert_eq!(s.says(&mods, "scoreboard players set new n 1"), ["Set [n] for new to 1"], "a player may");

    // Entities.
    for i in 0..limits::COMMAND_WORLD_ENTITIES - 1 {
        s.cow((i % 10) as f64);
    }
    assert_eq!(run(&mut s, "summon cow 8 61 8"), (1, json!([])));
    let no = json!(["There are too many entities for a mod to add one"]);
    for line in ["summon cow 8 61 8", "execute summon cow run list", "loot spawn 8 61 8 loot minecraft:entities/cow"] {
        assert_eq!(run(&mut s, line), (0, no.clone()), "{line}");
    }
    assert_eq!(s.says(&mods, "summon cow 8 61 8"), ["Summoned new Cow"]);
}

#[test]
fn a_command_too_big_for_a_mods_fuel_ends_and_stops_it() {
    for line in ["function t:forever", "execute as @e as @e as @e as @e run try_me", "fill -16 70 -16 15 101 15 stone"]
    {
        let f = Folder::new("too-big");
        let request = json!({"op": "command.run", "command": line});
        let handler = commander(&[register("try_me", json!({}))], &[request.clone(), request.clone(), request], "", "");
        f.code("gems", &handler);
        let mods = f.start();
        let mut s = Scene::new();
        for x in 0..60 {
            s.cow(f64::from(x % 10) * 0.5);
        }
        s.functions(&[(
            "forever",
            &("fill 0 70 0 15 85 15 stone\nfill 0 70 0 15 85 15 air\n".repeat(20) + "function t:forever"),
        )]);
        let started = std::time::Instant::now();
        let says = s.says(&mods, "try_me");
        assert!(started.elapsed().as_secs() < 20, "{line} took {:?}", started.elapsed());
        assert!(
            matches!(&*says, [one] if one.starts_with("The mod gems was stopped: ") && one.contains("fuel")),
            "{line}: {says:?}"
        );
        assert!(!mods.is_running("gems"));
        // The game goes on.
        assert_eq!(s.says(&mods, "execute if entity @a"), ["Test passed. Count: 2"]);
    }
}

// Scores.

#[test]
fn scores_are_the_scoreboards_own() {
    let f = Folder::new("scores");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    s.cow(2.0);
    let ask = |s: &mut Scene, op: &str, args: Value| {
        let mut request = args;
        request["op"] = json!(format!("score.{op}"));
        mods.refill();
        s.op(&mods, request)
    };
    let create = |name: &str| json!({"action": "create", "name": name});
    assert_eq!(ask(&mut s, "objective", create("gems")), Ok(json!(true)));
    assert_eq!(ask(&mut s, "objective", create("gems")), Ok(json!(false)), "it is there");
    let titled =
        json!({"action": "create", "name": "hp", "criterion": "health", "title": {"text": "HP", "color": "red"}});
    assert_eq!(ask(&mut s, "objective", titled), Ok(json!(true)));
    let list = ask(&mut s, "objective", json!({"action": "list"})).unwrap();
    assert_eq!(list[0], json!({"name": "gems", "criterion": "dummy", "title": "gems", "display": "integer"}));
    assert_eq!((&list[1]["criterion"], &list[1]["display"]), (&json!("health"), &json!("hearts")));
    assert!(list[1]["title"].to_string().contains(r#""color":"red""#), "{list}");
    // The same as the command makes, and a title listed can be given.
    s.says(&mods, r#"scoreboard objectives add hp2 health {"text":"HP","color":"red"}"#);
    let title = |s: &Scene, name: &str| s.board.objective(name).unwrap().display_name.clone();
    assert_eq!(title(&s, "hp"), title(&s, "hp2"));
    let again = json!({"action": "create", "name": "hp3", "title": list[1]["title"]});
    assert_eq!(ask(&mut s, "objective", again), Ok(json!(true)));
    assert_eq!(title(&s, "hp3").to_string(), "HP");

    // Players by UUID or name, others by name.
    let of = |holder: &str| json!({"objective": "gems", "holder": holder});
    let with = |holder: &str, value: i64| json!({"objective": "gems", "holder": holder, "value": value});
    assert_eq!(ask(&mut s, "get", of("Ada")), Ok(Value::Null));
    assert_eq!(ask(&mut s, "add", with(&offline_uuid("Ada"), 5)), Ok(json!(5)));
    assert_eq!(ask(&mut s, "add", with("ada", -7)), Ok(json!(-2)), "an online player's name in any case");
    assert_eq!(ask(&mut s, "get", of("Ada")), Ok(json!(-2)));
    assert_eq!(s.score("Ada", "gems"), Some(-2));
    assert_eq!(ask(&mut s, "set", with("#total", 2_147_483_647)), Ok(json!(i32::MAX)));
    assert_eq!(ask(&mut s, "add", with("#total", 1)), Ok(json!(i32::MIN)), "as /scoreboard goes round");
    // A player who left, by the UUID.
    assert_eq!(ask(&mut s, "set", with("Zoe", 3)), Ok(json!(3)));
    assert_eq!(ask(&mut s, "get", of(&offline_uuid("Zoe").to_uppercase())), Ok(json!(3)));
    // An entity.
    let cow = s.server(&mods, |g| values::target_uuid(g, crate::commands::Target::Entity(0, Key::Mob(0))).unwrap());
    assert_eq!(ask(&mut s, "set", with(&cow, 9)), Ok(json!(9)));
    assert_eq!(s.says(&mods, "execute if entity @e[type=cow,scores={gems=9}]"), ["Test passed. Count: 1"]);

    for (op, args, says) in [
        ("get", json!({"objective": "none", "holder": "Ada"}), "there is no objective \"none\""),
        ("get", json!({"objective": "a b", "holder": "Ada"}), "\"objective\" must be"),
        ("get", of(""), "\"holder\" must be"),
        ("get", of("@a"), "\"holder\" must be"),
        ("get", of("*"), "\"holder\" must be"),
        ("get", of("a b"), "\"holder\" must be"),
        ("get", of(&"x".repeat(65)), "\"holder\" must be"),
        ("get", of("00000000-0000-0000-0000-000000000001"), "no player, loaded entity or score"),
        ("set", with("Ada", 1 << 31), "\"value\""),
        ("set", of("Ada"), "\"value\""),
        ("objective", json!({"action": "rename", "name": "gems"}), "\"action\""),
        ("objective", json!({"action": "create", "name": "x", "criterion": "wishes"}), "there is no criterion"),
        ("objective", json!({"action": "create", "name": "x", "title": 5}), "\"title\""),
        ("objective", json!({"action": "create", "name": "x", "title": "y".repeat(5000)}), "\"title\" is longer"),
        ("objective", json!({"action": "create", "name": "é"}), "\"name\" must be"),
        ("display", json!({"slot": "sky", "objective": "gems"}), "there is no slot \"sky\""),
        ("display", json!({"slot": "sidebar", "objective": "none"}), "there is no objective"),
        ("set", json!({"objective": "hp", "holder": "Ada", "value": 3}), ""),
    ] {
        let error = ask(&mut s, op, args.clone()).expect_err(&args.to_string());
        assert!(error.contains(says), "{op} {args}: {error}");
    }

    let show = |slot: &str, objective: Value| json!({"slot": slot, "objective": objective});
    assert_eq!(ask(&mut s, "display", show("sidebar", json!("gems"))), Ok(json!(true)));
    assert_eq!(ask(&mut s, "display", show("sidebar", json!("gems"))), Ok(json!(false)));
    let shown = |s: &Scene, slot| s.board.display(slot).map(|o| o.name.clone());
    assert_eq!(shown(&s, DisplaySlot::from_name("sidebar").unwrap()).as_deref(), Some("gems"));
    assert_eq!(ask(&mut s, "display", show("sidebar", Value::Null)), Ok(json!(true)));
    assert_eq!(shown(&s, DisplaySlot::from_name("sidebar").unwrap()), None);
    assert_eq!(ask(&mut s, "display", show("sidebar.team.red", json!("hp"))), Ok(json!(true)));

    let remove = |name: &str| json!({"action": "remove", "name": name});
    assert_eq!(ask(&mut s, "objective", remove("gems")), Ok(json!(true)));
    assert_eq!(ask(&mut s, "objective", remove("gems")), Ok(json!(false)));
    assert!(ask(&mut s, "get", of("Ada")).is_err());
    assert_eq!(s.outputs, [], "nobody is told");
}

#[test]
fn a_scoreboard_a_mod_filled_takes_no_more_from_it() {
    let f = Folder::new("many-scores");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    s.says(&mods, "scoreboard objectives add n dummy");
    s.says(&mods, "scoreboard objectives add t trigger");
    s.server(&mods, |g| {
        for i in 0..limits::SCORE_HOLDERS {
            g.board_mut().set(&format!("h{i}"), "n", 1, None);
        }
    });
    let set = |holder: &str| json!({"op": "score.set", "objective": "n", "holder": holder, "value": 2});
    assert_eq!(s.op(&mods, set("another")), Err("the scoreboard has too many scores".into()));
    assert_eq!(s.op(&mods, set("h5")), Ok(json!(2)));
    for i in 0..limits::SCORE_OBJECTIVES - 1 {
        s.says(&mods, &format!("scoreboard objectives add o{i} dummy"));
    }
    mods.refill();
    let one = json!({"op": "score.objective", "action": "create", "name": "more"});
    assert_eq!(s.op(&mods, one), Err("there are too many objectives".into()));
}

// Sounds and particles.

#[test]
fn sounds_reach_those_who_are_near_or_named() {
    let f = Folder::new("sounds");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    s.players[1].1.player.pos = FEET + DVec3::X * 40.0;
    let play = |s: &mut Scene, more: Value| {
        let mut request = json!({"op": "effect.sound", "sound": "minecraft:block.bell.use"});
        for (k, v) in more.as_object().unwrap() {
            request[k] = v.clone();
        }
        mods.begin_tick();
        s.op(&mods, request)
    };
    let heard = |s: &Scene| -> Vec<(u32, String, usize, DVec3, f32, f32)> {
        let one = |o: &Output| match o {
            Output::Sound(id, p) => (id.0, p.sound.clone(), p.source, p.pos, p.volume, p.pitch),
            other => panic!("{other:?}"),
        };
        s.outputs.iter().map(one).collect()
    };
    let here = json!(FEET.to_array());
    let bell = |id, pos, volume| (id, "block.bell.use".to_owned(), 0, pos, volume, 1.0);
    let far = FEET + DVec3::X * 40.0;
    // Everyone where they are; those near a place; named ones; at an entity.
    assert_eq!(play(&mut s, json!({})), Ok(json!(2)));
    assert_eq!(heard(&s), [bell(0, FEET, 1.0), bell(1, far, 1.0)]);
    assert_eq!(play(&mut s, json!({"level": "minecraft:overworld", "pos": here})), Ok(json!(1)));
    assert_eq!(heard(&s), [bell(0, FEET, 1.0)]);
    assert_eq!(play(&mut s, json!({"level": "minecraft:overworld", "pos": here, "volume": 3})), Ok(json!(2)));
    assert_eq!(play(&mut s, json!({"level": "minecraft:the_end", "pos": here, "volume": 3})), Ok(json!(0)));
    assert_eq!(play(&mut s, json!({"players": ["bo", offline_uuid("Bo")]})), Ok(json!(1)));
    assert_eq!(heard(&s), [bell(1, far, 1.0)]);
    let at_bo = json!({"entity": offline_uuid("Bo"), "category": "ui", "pitch": 0.5, "sound": "gems:chime"});
    assert_eq!(play(&mut s, at_bo), Ok(json!(1)));
    assert_eq!(heard(&s), [(1, "gems:chime".to_owned(), 9, far, 1.0, 0.5)]);
    let quiet = json!({"players": ["Bo"], "level": "minecraft:overworld", "pos": here, "min_volume": 0.25});
    assert_eq!(play(&mut s, quiet), Ok(json!(1)));
    assert_eq!(heard(&s), [bell(1, far - DVec3::X * 2.0, 0.25)]);
    for bad in [
        json!({"sound": "A B"}),
        json!({"sound": 5}),
        json!({"pos": here}),
        json!({"level": "minecraft:overworld", "pos": here, "entity": offline_uuid("Ada")}),
        json!({"entity": "nobody"}),
        json!({"players": ["Zoe"]}),
        json!({"players": "Ada"}),
        json!({"players": vec!["Ada"; 257]}),
        json!({"category": "sky"}),
        json!({"volume": -1}),
        json!({"volume": 1e300}),
        json!({"pitch": 3}),
        json!({"min_volume": 2}),
    ] {
        assert!(play(&mut s, bad.clone()).is_err(), "{bad}");
        assert_eq!(s.outputs, [], "{bad}");
    }

    let stop = |more: Value| {
        let mut request = json!({"op": "effect.stop_sound"});
        for (k, v) in more.as_object().unwrap() {
            request[k] = v.clone();
        }
        request
    };
    assert_eq!(s.op(&mods, stop(json!({}))), Ok(Value::Null));
    assert_eq!(s.outputs, [Output::StopSound(PlayerId(0), None, None), Output::StopSound(PlayerId(1), None, None)]);
    let one = json!({"players": ["Bo"], "sound": "minecraft:block.bell.use", "category": "block"});
    assert_eq!(s.op(&mods, stop(one)), Ok(Value::Null));
    assert!(matches!(&*s.outputs, [Output::StopSound(PlayerId(1), Some(4), Some(_))]), "{:?}", s.outputs);
    assert!(s.op(&mods, stop(json!({"sound": "A B"}))).is_err());
}

#[test]
fn particles_show_near_someone_and_are_bounded() {
    let f = Folder::new("particles");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    let show = |s: &mut Scene, more: Value| {
        let mut request = json!({"op": "effect.particle", "particle": "flame", "level": "minecraft:overworld", "pos": FEET.to_array()});
        for (k, v) in more.as_object().unwrap() {
            request[k] = v.clone();
        }
        s.entities.particles.drain().for_each(drop);
        let seen = s.op(&mods, request);
        (seen, s.entities.particles.len())
    };
    let (seen, made) = show(&mut s, json!({}));
    assert_eq!((seen, made > 0), (Ok(json!(2)), true));
    let block =
        json!({"particle": "minecraft:block{block_state:'stone'}", "count": 5, "delta": [0.5, 0, 0.5], "speed": 0.1});
    let (seen, made) = show(&mut s, block);
    assert_eq!((seen, made > 0), (Ok(json!(2)), true));
    assert_eq!(show(&mut s, json!({"players": ["Bo"]})).0, Ok(json!(1)));
    // Too far for anyone, unless it is forced.
    let high = json!([8.5, 161.0, 8.5]);
    assert_eq!(show(&mut s, json!({"pos": high})), (Ok(json!(0)), 0));
    assert_eq!(show(&mut s, json!({"pos": high, "force": true})).0, Ok(json!(2)));
    for bad in [
        json!({"particle": "sparkle"}),
        json!({"particle": "flame flame"}),
        json!({"particle": "dust"}),
        json!({"particle": "x".repeat(1025)}),
        json!({"level": null}),
        json!({"pos": [1, 2]}),
        json!({"pos": [1e300, 0, 0]}),
        json!({"delta": 5}),
        json!({"count": -1}),
        json!({"count": 16_385}),
        json!({"count": 1.5}),
        json!({"speed": -0.5}),
        json!({"speed": 1e300}),
        json!({"players": ["Zoe"]}),
    ] {
        let (seen, made) = show(&mut s, bad.clone());
        assert!(seen.is_err() && made == 0, "{bad}");
    }
    // What is left of this tick's, then a new tick's.
    mods.begin_tick();
    assert!(show(&mut s, json!({"count": 16_384})).0.is_ok());
    assert!(show(&mut s, json!({})).0.unwrap_err().contains("in a tick"));
    mods.begin_tick();
    assert!(show(&mut s, json!({})).0.is_ok());
}

#[test]
fn a_mod_plays_only_so_many_sounds_in_a_tick() {
    let f = Folder::new("many-sounds");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    let play = json!({"op": "effect.sound", "sound": "block.bell.use", "players": ["Ada"]});
    for i in 0..limits::SOUNDS_PER_TICK {
        assert!(s.op(&mods, play.clone()).is_ok(), "{i}");
        mods.refill();
    }
    assert_eq!(s.op(&mods, play.clone()), Err("a mod can play 256 sounds in a tick".into()));
    mods.begin_tick();
    assert!(s.op(&mods, play).is_ok());
}

/// What the work behind the operations costs in real time, for the numbers
/// in `limits.rs`: about 0.5 ms for each million of fuel. Run with
/// `cargo test --profile ci --lib mods::tests::commands::how_long -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn how_long_the_work_takes() {
    let f = Folder::new("time-commands");
    f.code("puppet", &puppet());
    let mut mods = f.start();
    let mut s = Scene::new();
    for i in 0..200 {
        s.cow(f64::from(i % 20) * 0.3);
    }
    s.says(&mods, "scoreboard objectives add n dummy");
    s.server(&mods, |g| (0..5000).for_each(|i| g.board_mut().set(&format!("h{i}"), "n", 1, None)));
    s.functions(&[
        ("f", &"scoreboard players add x n 1\n".repeat(1000)),
        ("g", &"execute as @a run tag @s add x\n".repeat(500)),
    ]);
    let run = |line: &str| json!({"op": "command.run", "command": line});
    let here = json!(FEET.to_array());
    let level = "minecraft:overworld";
    let requests = [
        run("list"),
        run("scoreboard players add x n 1"),
        run("scoreboard players operation x n += h7 n"),
        run("scoreboard players list"),
        run("scoreboard players reset h9"),
        run("nothing_like_it"),
        run("give Ada diamond_sword 1"),
        run("tellraw @a {\"text\":\"hello\",\"color\":\"red\"}"),
        run("effect give @a speed 1 1"),
        run("execute if entity @e[type=cow]"),
        run("execute as @e run execute if entity @e[type=pig]"),
        run("execute as @e at @s run execute if block ~ ~-1 ~ stone"),
        run("data get entity Ada"),
        run("data get entity @e[type=cow,limit=1]"),
        run("tag @e add seen"),
        run("tp @e[type=cow] ~ ~ ~"),
        run("summon cow 8 61 8"),
        run("spreadplayers 8 8 1 8 false @e[type=cow]"),
        run("fill 0 70 0 15 85 15 stone"),
        run("fill 0 70 0 15 85 15 air"),
        run("fill 0 70 0 15 85 15 glowstone"),
        run("fill 0 70 0 15 85 15 chest"),
        run("fill 0 70 0 15 85 15 air"),
        run("clone 0 55 0 15 60 15 0 90 0"),
        run("fillbiome 0 60 0 15 75 15 minecraft:desert"),
        run("setblock 3 75 3 stone"),
        run("setblock 3 75 3 air"),
        run("function t:f"),
        run("function t:g"),
        run("place feature minecraft:oak 5 61 5"),
        run("place structure minecraft:village_plains 5 61 5"),
        run("locate structure minecraft:village_plains"),
        run("locate structure minecraft:mansion"),
        run("locate biome minecraft:mushroom_fields"),
        run("loot give Ada loot minecraft:chests/simple_dungeon"),
        run("recipe give Ada *"),
        run("advancement grant Ada everything"),
        run("advancement revoke Ada everything"),
        run("particle flame 8 61 8 1 1 1 0 1000"),
        run("playsound minecraft:block.bell.use master @a"),
        json!({"op": "score.get", "objective": "n", "holder": "h5"}),
        json!({"op": "score.set", "objective": "n", "holder": "h5", "value": 3}),
        json!({"op": "score.set", "objective": "n", "holder": "brand_new", "value": 3}),
        json!({"op": "score.get", "objective": "n", "holder": offline_uuid("h4999")}),
        json!({"op": "score.objective", "action": "list"}),
        json!({"op": "score.objective", "action": "create", "name": "more"}),
        json!({"op": "score.objective", "action": "remove", "name": "more"}),
        json!({"op": "score.display", "slot": "sidebar", "objective": "n"}),
        json!({"op": "effect.sound", "sound": "block.bell.use"}),
        json!({"op": "effect.stop_sound"}),
        json!({"op": "effect.particle", "particle": "flame", "level": level, "pos": here, "count": 1}),
        json!({"op": "effect.particle", "particle": "flame", "level": level, "pos": here, "count": 1000}),
        json!({"op": "effect.particle", "particle": "heart", "level": level, "pos": here, "count": 16_384}),
    ];
    let ops = requests.len();
    // Then each of these a hundred times in a function, whose text nobody
    // reads: the command's own price.
    s.says(&mods, r#"data merge storage t:s {list:[1,2,3,4,5,6,7,8,9],m:{a:1b,b:"two"}}"#);
    let in_functions = [
        "scoreboard players add x n 1",
        "scoreboard players set new n 1",
        "scoreboard players operation x n += h7 n",
        "execute if score x n matches 5..",
        "give Ada stone",
        "clear Ada stone 1",
        "item replace entity Ada hotbar.0 with diamond_sword[custom_name='Edge']",
        "loot give Ada loot minecraft:chests/simple_dungeon",
        "loot spawn 8 61 8 loot minecraft:entities/zombie",
        "recipe give Ada *",
        "recipe take Ada *",
        "advancement grant Ada everything",
        "advancement revoke Ada everything",
        "xp add Ada 1",
        "effect give Ada speed 1 1",
        "effect clear Ada",
        "enchant Ada sharpness",
        "attribute Ada max_health get",
        "attribute Ada max_health base set 20",
        "gamemode survival Ada",
        "tag Ada add x",
        "tag Ada list",
        "tellraw Ada {\"text\":\"hello\",\"color\":\"red\"}",
        "tellraw Ada {\"selector\":\"@e[type=cow]\"}",
        "title Ada actionbar \"x\"",
        "say hello",
        "msg Ada hello",
        "data get entity Ada",
        "data get entity Ada Pos[0]",
        "data get entity @e[type=cow,limit=1]",
        "data modify storage t:s copy set from entity Ada",
        "data modify storage t:s m.a set value 5b",
        "data modify storage t:s list append from storage t:s m",
        "data get storage t:s",
        "execute if data entity Ada {OnGround:1b}",
        "execute if entity @e[type=cow,nbt={OnGround:5b}]",
        "execute if entity @e[type=cow,limit=1,sort=nearest]",
        "execute if entity @e[type=cow,limit=1,sort=random]",
        "execute if entity @e[type=cow,scores={n=5}]",
        "execute if entity @e[type=cow,predicate=t:none]",
        "execute if block 8 60 8 stone",
        "execute if blocks 0 55 0 15 60 15 0 90 0 all",
        "execute if biome 8 61 8 plains",
        "execute if items entity Ada container.* stone",
        "execute positioned over motion_blocking if entity @p",
        "execute summon cow run tag @s add new",
        "summon cow 8 61 8",
        "summon zombie 8 61 8 {Health:5f,CustomName:'x'}",
        "tp Ada ~ ~ ~",
        "tp Ada ~ ~ ~ facing entity @n[type=cow]",
        "rotate Ada 0 0",
        "ride Ada dismount",
        "spawnpoint Ada",
        "setblock 3 75 3 stone",
        "setblock 3 75 3 chest{Items:[{Slot:0b,id:'stone'}]}",
        "setblock 3 75 3 air",
        "fill 0 70 0 3 73 3 stone",
        "fill 0 70 0 3 73 3 air",
        "particle flame 8 61 8 1 1 1 0 1000",
        "particle flame 8 61 8 1 1 1 0 10",
        "playsound minecraft:block.bell.use master @a 8 61 8",
        "stopsound @a",
        "random value 1..100",
        "compute 1 + 2",
        "schedule function t:f 5t",
        "schedule clear t:f",
        "bossbar list",
        "team list",
        "team add red",
        "team join red Ada",
        "trigger n",
        "forceload query",
        "worldborder get",
        "tick query",
        "waypoint list",
        "stopwatch create t:w",
        "stopwatch query t:w",
        "dialog clear Ada",
        "swing Ada",
        "damage Ada 0.01",
        "kill @e[type=pig]",
        "function t:empty",
        "function t:macro {a:1}",
        "return run list",
        "time add 1",
        "weather clear",
        "gamerule keep_inventory",
        "difficulty",
        "list",
        "seed",
        "me waves",
        // Two lines that undo each other, so that each changes something.
        "recipe give Ada *\nrecipe take Ada *",
        "advancement grant Ada everything\nadvancement revoke Ada everything",
        "setblock 3 75 3 stone\nsetblock 3 75 3 air",
        "setblock 3 75 3 redstone_block\nsetblock 3 75 3 air",
        "setblock 3 75 3 glowstone\nsetblock 3 75 3 air",
        "fill 0 70 0 3 73 3 stone\nfill 0 70 0 3 73 3 air",
        "fill 0 70 0 3 73 3 glowstone\nfill 0 70 0 3 73 3 air",
        "fill 0 70 0 3 73 3 water\nfill 0 70 0 3 73 3 air",
        "fill 0 70 0 3 73 3 chest\nfill 0 70 0 3 73 3 air",
        "scoreboard players add * n 1",
        "scoreboard players operation x n += * n",
        "scoreboard players operation @a n += @e n",
        "scoreboard players enable * t",
        "team join red *\nteam leave *",
        "execute store result score * n run list",
        "scoreboard players list x",
        "execute if data entity Ada {OnGround:1b} run list",
        "tellraw @a [{\"score\":{\"name\":\"x\",\"objective\":\"n\"}},{\"nbt\":\"Pos\",\"entity\":\"@e[type=cow]\"}]",
        "place feature oak 5 61 5",
        "locate biome deep_dark",
        "particle flame 8 61 8 1 1 1 0 2000000000",
        "spreadplayers 8 8 1 8 false @a",
        "effect give @e speed 1 1\neffect clear @e",
        "fillbiome 0 60 0 3 63 3 desert\nfillbiome 0 60 0 3 63 3 plains",
        "tag Ada add x\ntag Ada remove x",
        "team join red Ada\nteam leave Ada",
        "scoreboard objectives add q dummy\nscoreboard objectives remove q",
        "bossbar add t:b \"x\"\nbossbar set t:b players @a\nbossbar remove t:b",
        "forceload add 0 0\nforceload remove 0 0",
        "gamemode creative Ada\ngamemode survival Ada",
        "attribute Ada max_health modifier add t:m 1 add_value\nattribute Ada max_health modifier remove t:m",
        "fillbiome 0 60 0 15 75 15 minecraft:desert",
        "fillbiome 0 60 0 15 75 15 minecraft:plains",
    ];
    // What has one price however long it takes, by itself.
    let mut slow: Vec<(f64, String)> = Vec::new();
    let mut time = |name: String, work: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        work();
        slow.push((start.elapsed().as_secs_f64() * 1000.0, name));
    };
    use crate::commands::locate::{Locate, STRUCTURES, search};
    use crate::world::terrain::{Biome, Dimension, Generator};
    let from = glam::IVec3::new(8, 61, 8);
    for level in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
        let generator = Generator::with_generation(3, level, crate::world::terrain::Generation::LATEST);
        for name in STRUCTURES {
            let what = Locate::Structure(name.into());
            time(format!("{level:?} {name}"), &mut || _ = search(&generator, from, &what));
        }
        let here = |b: &&Biome| match level {
            Dimension::Overworld => b.is_overworld(),
            Dimension::Nether => b.nether().is_some(),
            Dimension::End => b.is_end(),
            Dimension::Custom(_) => unreachable!("this probe visits the three built-in levels"),
        };
        for &biome in Biome::ALL.iter().filter(here) {
            let what = Locate::Biome(biome);
            time(format!("{level:?} {what:?}"), &mut || _ = search(&generator, from, &what));
        }
    }
    for name in crate::world::World::feature_names() {
        time(format!("feature {name}"), &mut || _ = s.world.place_feature(name, from));
    }
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    slow.iter().take(12).for_each(|(millis, name)| println!("{millis:8.3} ms alone: {name}"));
    let requests: Vec<Value> =
        requests.into_iter().chain(in_functions.iter().map(|_| run("function t:many"))).collect();
    for (i, request) in requests.into_iter().enumerate() {
        let mut text = request.to_string().chars().take(90).collect::<String>();
        if let Some(line) = i.checked_sub(ops).map(|i| in_functions[i]) {
            let many = 100;
            let files = [("many", format!("{line}\n").repeat(many)), ("empty", String::new())];
            let mut files: Vec<(String, Vec<u8>)> =
                files.map(|(id, text)| (format!("t:{id}"), text.into_bytes())).into();
            files.push(("t:macro".into(), b"$scoreboard players add x n $(a)".to_vec()));
            files.push(("t:f".into(), b"list".to_vec()));
            let library = FunctionLibrary::from_files(files, Vec::new());
            if !library.errors.is_empty() {
                println!("{line}: {:?}", library.errors);
                continue;
            }
            s.functions = Functions::new(library, Schedule::default());
            text = format!("{many} x {line}");
        }
        // The first time changes something; the best of the others may not.
        let mut runs: Vec<(f64, u64)> = Vec::new();
        let mut said = String::new();
        for _ in 0..3 {
            for _ in 0..10 {
                mods.begin_tick();
            }
            let before = fuel(&mods, "puppet");
            let start = std::time::Instant::now();
            let mut view = View::default();
            let wanted = request.clone();
            let reply = s.server(&mods, |server| {
                mods.call("puppet", Event::Message, wanted, Some(Access { server, view: &mut view }))
            });
            let millis = start.elapsed().as_secs_f64() * 1000.0;
            said = format!("{reply:?}").chars().skip(17).take(100).collect();
            if !mods.is_running("puppet") {
                println!("{:8.3} ms/M {millis:8.3} ms {text} stopped it: {said}", millis / 50.0);
                mods = f.start();
                runs.clear();
                break;
            }
            runs.push((millis, before - fuel(&mods, "puppet")));
        }
        if runs.is_empty() {
            continue;
        }
        let first = runs[0];
        let best = runs[1..].iter().copied().fold((f64::MAX, 0), |a, b| if b.0 < a.0 { b } else { a });
        let each = |(millis, cost): (f64, u64)| millis / cost.max(1) as f64 * 1e6;
        println!("{:8.3} {:8.3} ms/M {:8.3} ms {:>10} {text} | {said}", each(first), each(best), best.0, best.1);
        s.entities.particles.drain().for_each(drop);
        s.entities.mobs.truncate(200);
        s.entities.items.clear();
    }
}

mod review;
