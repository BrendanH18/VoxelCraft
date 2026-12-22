//! The table of mods' commands and how their lines are read. What runs is
//! tested with real mods (`crate::mods`, the game's `app::mods`).

use super::super::{Known, complete, handles, parses, suggestions_with};
use super::*;

fn arg(name: &str, kind: Kind) -> Arg {
    Arg { name: name.into(), kind, optional: false }
}

fn opt(name: &str, kind: Kind) -> Arg {
    Arg { optional: true, ..arg(name, kind) }
}

fn word(name: &str) -> Arg {
    arg(name, Kind::Literal)
}

fn command(mod_id: &str, name: &str, forms: Vec<Vec<Arg>>) -> ModCommand {
    ModCommand { forms, ..ModCommand::new(mod_id, "Gems", name, PermissionLevel::All) }
}

fn add(mod_id: &str, name: &str, forms: Vec<Vec<Arg>>) -> Registration {
    register(command(mod_id, name, forms)).unwrap().0
}

fn players() -> Vec<String> {
    vec!["Ada".into(), "Bo".into()]
}

/// What a line reads as: each argument's name and Rust's own words for it.
fn read(line: &str) -> Result<Vec<(String, String)>, SyntaxError> {
    let players = players();
    match super::super::parse::parse(&mut Reader::new(line, &players))? {
        Cmd::Mod(cmd) => Ok(cmd.args.iter().map(|(name, given)| (name.clone(), format!("{given:?}"))).collect()),
        other => panic!("{line}: {other:?}"),
    }
}

/// The message of a line that is wrong, and the text the cursor is after.
#[track_caller]
fn wrong(line: &str) -> (String, &str) {
    let e = read(line).expect_err(line);
    (e.message, &line[..e.at])
}

/// What is offered at the end of `line`, and what is typed of it.
fn offered(line: &str, level: PermissionLevel) -> (&str, Vec<String>) {
    let (at, words) = suggestions_with(line, &players(), &Known::default(), level, false).unwrap_or_default();
    (&line[at..], words)
}

/// What is typed, what of it is before the cursor, and the message.
type Wrong = (&'static str, &'static str, &'static str);

const INCOMPLETE: &str = "Unknown or incomplete command. See below for error";

#[test]
fn a_command_answers_to_two_names_until_it_goes() {
    let before = changes();
    assert!(!any() && find("heal").is_none() && words("").is_empty());
    let (heal, names) = register(command("gems", "heal", vec![vec![]])).unwrap();
    assert_eq!(names, ["heal", "gems:heal"]);
    assert!(any() && changes() != before);
    assert!(Arc::ptr_eq(&find("heal").unwrap(), heal.command()));
    assert!(Arc::ptr_eq(&find("gems:heal").unwrap(), heal.command()));
    assert!(find("Heal").is_none() && find("other:heal").is_none() && find("gems").is_none());
    assert!(handles("/heal", &[]) && parses("/gems:heal", &[]) && !handles("/health", &[]));
    // Long names are offered once something is typed.
    assert_eq!((words(""), words("g")), (vec!["heal".to_owned()], vec!["gems:heal".into(), "heal".into()]));

    let kept = heal.command().clone();
    drop(heal);
    assert!(!any() && !kept.is_on() && find("heal").is_none() && find("gems:heal").is_none());
    assert!(!handles("/heal", &[]) && !parses("/gems:heal", &[]));
    assert_eq!(read("heal").unwrap_err().message, INCOMPLETE);
}

#[test]
fn two_mods_with_one_name_take_it_in_turn() {
    let (first, names) = register(command("aaa", "heal", vec![vec![]])).unwrap();
    assert_eq!(names, ["heal", "aaa:heal"]);
    let (second, names) = register(command("bbb", "heal", vec![vec![]])).unwrap();
    assert_eq!(names, ["bbb:heal"]);
    let (third, names) = register(command("ccc", "heal", vec![vec![]])).unwrap();
    assert_eq!(names, ["ccc:heal"]);
    assert_eq!(words(""), ["bbb:heal", "ccc:heal", "heal"]);
    // One mod can't have a name twice.
    assert_eq!(
        register(command("bbb", "heal", vec![vec![]])).unwrap_err(),
        "the command \"heal\" is registered already"
    );
    assert_eq!(find("heal").unwrap().mod_id, "aaa");
    drop(second);
    assert_eq!(find("heal").unwrap().mod_id, "aaa");
    assert!(find("bbb:heal").is_none());
    drop(first);
    assert_eq!(find("heal").unwrap().mod_id, "ccc");
    drop(third);
    assert!(!any());
}

#[test]
fn the_games_own_commands_cant_be_taken() {
    for name in
        ["give", "say", "execute", "help", "op", "stop", "save-all", "observe", "kick", "publish", "splitscreen"]
    {
        let (one, names) = register(command("gems", name, vec![vec![arg("all", Kind::Greedy)]])).unwrap();
        assert_eq!(names, [format!("gems:{name}")]);
        assert!(find(name).is_none());
        assert!(matches!(
            super::super::parse::parse(&mut Reader::new(&format!("gems:{name} a b"), &[])),
            Ok(Cmd::Mod(_))
        ));
        drop(one);
    }
    // Every word the older parser takes, whatever its arguments.
    for name in crate::agent::command::command_names() {
        assert!(reserved(name), "{name}");
    }
    assert!(RESERVED.is_sorted(), "keep the list in order");
}

#[test]
fn there_are_only_so_many() {
    let kept: Vec<_> =
        (0..limits::COMMANDS_ALL).map(|i| add(&format!("m{}", i % 40), &format!("c{i}"), vec![vec![]])).collect();
    let error = register(command("gems", "heal", vec![vec![]])).unwrap_err();
    assert_eq!(error, "the mods have 1024 commands, the most there can be");
    assert!(find("heal").is_none());
    drop(kept);
    assert!(!any());
}

#[test]
fn another_threads_mods_turn_theirs_off() {
    let heal = add("gems", "heal", vec![vec![]]);
    std::thread::spawn(move || drop(heal)).join().unwrap();
    // It is still in this thread's table, and not found there.
    assert!(find("heal").is_none() && words("").is_empty() && !handles("/heal", &[]));
    assert_eq!(read("heal").unwrap_err().message, INCOMPLETE);
}

#[test]
fn every_argument_reads_what_is_right() {
    let cases: &[(Kind, &[(&str, &str)])] = &[
        (Kind::Literal, &[("it", "Literal")]),
        (Kind::Word, &[("a-B_9.+", "Text(\"a-B_9.+\")")]),
        (
            Kind::Text,
            &[
                ("plain", "Text(\"plain\")"),
                ("\"two words\"", "Text(\"two words\")"),
                ("'it \\' is'", "Text(\"it ' is\")"),
                ("\"\"", "Text(\"\")"),
            ],
        ),
        (Kind::Greedy, &[("all of  it \"é", "Text(\"all of  it \\\"é\")")]),
        (Kind::Int(-2, 5), &[("-2", "Int(-2)"), ("5", "Int(5)")]),
        (Kind::Number(-0.5, 1e9), &[("-0.5", "Number(-0.5)"), ("7", "Number(7.0)")]),
        (Kind::Bool, &[("true", "Bool(true)"), ("false", "Bool(false)")]),
        (Kind::Choice(vec!["red".into(), "a:b".into()]), &[("red", "Text(\"red\")"), ("a:b", "Text(\"a:b\")")]),
    ];
    for (kind, lines) in cases {
        let _on = add("gems", "try", vec![vec![arg("it", kind.clone())]]);
        for (typed, given) in *lines {
            assert_eq!(read(&format!("try {typed}")).unwrap(), [("it".to_owned(), given.to_string())], "{typed}");
        }
    }
    for (kind, line) in [
        (Kind::Player, "@p"),
        (Kind::Player, "Ada"),
        (Kind::Player, "@a[limit=1]"),
        (Kind::Players, "@a[distance=..5]"),
        (Kind::Entity, "@n[type=cow]"),
        (Kind::Entity, "@s"),
        (Kind::Entities, "@e[type=cow,limit=3]"),
        (Kind::Pos, "~ ~1.5 ~"),
        (Kind::Pos, "^ ^ ^2"),
        (Kind::Pos, "1.5 2 -3"),
        (Kind::BlockPos, "~ ~1 ~-1"),
        (Kind::BlockPos, "1 2 -3"),
        (Kind::Block, "stone"),
        (Kind::Block, "minecraft:oak_log[axis=x]"),
        (Kind::Item, "diamond_sword[custom_name='Edge']"),
    ] {
        // The next argument starts where this one ends.
        let _on = add("gems", "try", vec![vec![arg("it", kind), arg("then", Kind::Word)]]);
        let read = read(&format!("try {line} next")).unwrap_or_else(|e| panic!("{line}: {e:?}"));
        assert_eq!(read[1], ("then".to_owned(), "Text(\"next\")".to_owned()), "{line}");
    }
}

#[test]
fn every_argument_says_what_is_wrong_as_the_games_do() {
    let one_player = "Only one player is allowed, but the provided selector allows more than one";
    let one_entity = "Only one entity is allowed, but the provided selector allows more than one";
    let only_players = "Only players may be affected by this command, but the provided selector includes entities";
    let mixed = "Cannot mix world and local coordinates (everything must either use ^ or not)";
    let cases: &[(Kind, &[Wrong])] = &[
        (Kind::Literal, &[("", "", INCOMPLETE), ("its", "", WRONG)]),
        (Kind::Word, &[("", "", INCOMPLETE), ("é", "", WRONG), ("\"a\"", "", WRONG)]),
        (
            Kind::Text,
            &[
                ("", "", INCOMPLETE),
                ("é", "", WRONG),
                ("\"open", "\"open", "Unclosed quoted string"),
                ("a b", "a", WRONG),
            ],
        ),
        (Kind::Greedy, &[("", "", INCOMPLETE)]),
        (
            Kind::Int(1, 5),
            &[
                ("", "", INCOMPLETE),
                ("x", "", "Expected integer"),
                ("1.5", "", "Invalid integer '1.5'"),
                ("9999999999", "", "Invalid integer '9999999999'"),
                ("0", "", "Integer must not be less than 1: found 0"),
                ("6", "", "Integer must not be more than 5: found 6"),
            ],
        ),
        (
            Kind::Number(0.0, 2.5),
            &[
                ("x", "", "Expected double"),
                ("1-2", "", "Invalid double '1-2'"),
                ("-1", "", "Double must not be less than 0.0: found -1.0"),
                ("2.75", "", "Double must not be more than 2.5: found 2.75"),
                // `readDouble` has no exponents: the number ends at the e.
                ("1e3", "1", WRONG),
            ],
        ),
        (
            Kind::Bool,
            &[("", "", "Expected boolean"), ("yes", "", "Invalid boolean: expected 'true' or 'false' but found 'yes'")],
        ),
        (Kind::Choice(vec!["red".into()]), &[("", "", INCOMPLETE), ("Red", "", WRONG), ("redder", "", WRONG)]),
        (Kind::Player, &[("@a", "^", one_player), ("@e[limit=1]", "^", only_players)]),
        (Kind::Players, &[("@e", "^", only_players)]),
        (Kind::Entity, &[("@e", "^", one_entity)]),
        (Kind::Pos, &[("~ ~", "", "Incomplete (expected 3 coordinates)"), ("~ ^ ~", "~ ", mixed)]),
        (Kind::BlockPos, &[("0.5 0 0", "", "Invalid integer '0.5'"), ("x 0 0", "", "Expected integer")]),
        (Kind::Block, &[("nope", "", "Unknown block type 'minecraft:nope'")]),
        (Kind::Item, &[("nope", "", "Unknown item 'minecraft:nope'")]),
    ];
    let mut failed = Vec::new();
    for (kind, lines) in cases {
        let _on = add("gems", "try", vec![vec![arg("it", kind.clone())]]);
        for (typed, before, message) in *lines {
            let line = format!("try {typed}");
            let got = wrong(&line);
            // Java's selector errors have their cursor at the line's start.
            let before = before.strip_prefix('^').map_or_else(|| format!("try {before}"), str::to_owned);
            if got != (message.to_string(), &*before) {
                failed.push(format!("{kind:?} {line:?}: {got:?}"));
            }
        }
        // With nothing at all there, and with something behind the last.
        assert_eq!(wrong("try"), (INCOMPLETE.into(), "try"));
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    let _on = add("gems", "try", vec![vec![]]);
    assert_eq!(wrong("try x"), (WRONG.into(), "try"));
    assert_eq!(wrong("try "), (INCOMPLETE.into(), "try"));
    assert_eq!(read("try").unwrap(), []);
}

#[test]
fn optional_arguments_may_be_left_out_from_the_end() {
    let _on = add("gems", "try", vec![vec![arg("a", Kind::Int(0, 9)), opt("b", Kind::Bool), opt("c", Kind::Greedy)]]);
    let names = |line: &str| read(line).map(|r| r.into_iter().map(|(n, _)| n).collect::<Vec<_>>());
    assert_eq!(names("try 1").unwrap(), ["a"]);
    assert_eq!(names("try 1 true").unwrap(), ["a", "b"]);
    assert_eq!(names("try 1 true and more").unwrap(), ["a", "b", "c"]);
    assert_eq!(
        wrong("try 1 maybe"),
        ("Invalid boolean: expected 'true' or 'false' but found 'maybe'".into(), "try 1 ")
    );
}

#[test]
fn the_form_that_got_furthest_says_what_is_wrong() {
    let forms = vec![
        vec![word("set"), arg("who", Kind::Player), arg("n", Kind::Int(1, 9))],
        vec![word("get"), arg("who", Kind::Player)],
        vec![word("get"), word("all")],
        vec![arg("n", Kind::Int(1, 9))],
        vec![arg("on", Kind::Bool)],
        vec![],
    ];
    let _on = add("gems", "try", forms);
    let names = |line: &str| read(line).unwrap().into_iter().map(|(n, _)| n).collect::<Vec<_>>();
    assert_eq!(names("try set Ada 3"), ["set", "who", "n"]);
    assert_eq!(names("try get Ada"), ["get", "who"]);
    // A selector could be "all" too: the first form that fits is taken.
    assert_eq!(names("try get all"), ["get", "who"]);
    assert_eq!((names("try 4"), names("try true"), names("try")), (vec!["n".into()], vec!["on".into()], vec![]));
    assert_eq!(wrong("try set Ada 0"), ("Integer must not be less than 1: found 0".into(), "try set Ada "));
    assert_eq!(wrong("try set Ada"), (INCOMPLETE.into(), "try set Ada"));
    // Several typed arguments could be here and each says something else.
    assert_eq!(wrong("try gett"), (WRONG.into(), "try "));
    assert_eq!(wrong("try 4 5"), (WRONG.into(), "try 4"));

    // Words alone say the same thing, and one typed argument its own.
    let _on = add("gems", "two", vec![vec![word("set")], vec![word("get")], vec![arg("n", Kind::Int(1, 9))]]);
    assert_eq!(wrong("two x"), ("Expected integer".into(), "two "));
    let _on = add("gems", "three", vec![vec![word("set")], vec![word("get")]]);
    assert_eq!(wrong("three x"), (WRONG.into(), "three "));
}

#[test]
fn completion_offers_what_can_come_next() {
    let all = PermissionLevel::Owners;
    let strings = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let forms = vec![
        vec![word("set"), arg("who", Kind::Player), arg("colour", Kind::Choice(strings(&["red", "rose", "blue"])))],
        vec![word("get"), arg("who", Kind::Player), opt("loud", Kind::Bool)],
        vec![word("get"), word("all")],
        vec![word("put"), arg("block", Kind::Block), arg("at", Kind::BlockPos)],
    ];
    let _on = add("gems", "try", forms);
    assert_eq!(offered("/try ", all), ("", strings(&["set", "get", "put"])));
    assert_eq!(offered("/try g", all), ("g", strings(&["get"])));
    assert_eq!(offered("/try set A", all), ("A", strings(&["Ada"])));
    assert_eq!(offered("/try get a", all), ("a", strings(&["Ada", "all"])));
    assert_eq!(offered("/try set Ada r", all), ("r", strings(&["red", "rose"])));
    assert_eq!(offered("/try get Ada ", all), ("", strings(&["false", "true"])));
    let blocks = offered("/try put oak_lo", all);
    assert!(blocks.0 == "oak_lo" && blocks.1.iter().any(|b| b.ends_with("oak_log")), "{blocks:?}");
    assert_eq!(offered("/gems:try s", all), ("s", strings(&["set"])));
    // The word itself, here and after `run`.
    assert_eq!(offered("/execute run tr", all).1, ["trigger", "try"].map(String::from));
    assert_eq!(offered("/execute run try p", all), ("p", strings(&["put"])));
    assert_eq!(offered("/execute run gems:", all).1, ["gems:try"].map(String::from));
    // Tab does as with the game's own.
    assert_eq!(complete("/try s", &players()).as_deref(), Some("/try set"));
    assert_eq!(complete("/try set Ada re", &players()).as_deref(), Some("/try set Ada red"));

    // Nothing for those who can't run it.
    let mut secret = command("gems", "secret", vec![vec![word("door")]]);
    secret.level = PermissionLevel::Gamemasters;
    let _secret = register(secret).unwrap();
    assert_eq!(offered("/secret ", PermissionLevel::All).1, Vec::<String>::new());
    assert_eq!(offered("/secret ", PermissionLevel::Gamemasters).1, ["door"].map(String::from));
    assert!(!PermissionLevel::Moderators.allows("/secret door"));
    assert!(!PermissionLevel::All.allows("/gems:secret") && PermissionLevel::All.allows("/try get all"));
}

/// The lines, and what is offered in them, are the game's own again when no
/// mod has a command, and stay so for its commands when one has.
#[test]
fn the_games_commands_read_the_same_beside_mods() {
    let lines = [
        "",
        "/",
        "/g",
        "/gi",
        "/give ",
        "/give A",
        "/give Ada dia",
        "/execute as @a run ",
        "/execute as @a run gi",
        "/give Ada diamond x",
        "/nope",
        "/nope x",
        "/execute run nope",
        "/return run sa",
        "/scoreboard players ",
        "/minecraft:give",
        "/data get entity @s ",
        "/tp ~ ~ ~",
        "/time set day",
        "/say hi there",
    ];
    let seen = || -> Vec<String> {
        let players = players();
        lines
            .iter()
            .map(|line| {
                let options = suggestions_with(line, &players, &Known::default(), PermissionLevel::Owners, false);
                let parsed = super::super::parse::parse(&mut Reader::new(line.trim_start_matches('/'), &players));
                format!("{line}: {options:?} {parsed:?} {} {}", handles(line, &players), parses(line, &players))
            })
            .collect()
    };
    let before = seen();
    // Names no line above begins to type.
    let on = add("zz", "zzz", vec![vec![arg("a", Kind::Greedy)], vec![]]);
    let with = seen();
    for (a, b) in before.iter().zip(&with) {
        // The one difference: the new word among the first words.
        assert_eq!(*a, b.replace(", \"zzz\"", ""));
    }
    drop(on);
    assert_eq!(seen(), before);
}

#[test]
fn a_long_line_is_refused_before_it_is_read() {
    let _on = add("gems", "try", vec![vec![arg("all", Kind::Greedy)]]);
    let fits = format!("try {}", "x".repeat(limits::COMMAND_LINE - 4));
    assert!(read(&fits).is_ok());
    assert_eq!(read(&format!("{fits}x")).unwrap_err().message, "The command is too long");
    // Behind other commands it is only as long as itself.
    assert!(matches!(
        super::super::parse::parse(&mut Reader::new(&format!("execute run {fits}"), &[])),
        Ok(Cmd::Execute(..))
    ));
}

#[test]
fn usage_is_what_help_shows() {
    let forms =
        vec![vec![word("set"), arg("who", Kind::Player), opt("n", Kind::Int(1, 9))], vec![opt("now", Kind::Literal)]];
    assert_eq!(command("gems", "try", forms).usage(), ["set <who> [<n>]", "[now]"]);
}
