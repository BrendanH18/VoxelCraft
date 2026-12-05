//! v1.5 Track 2: `/scoreboard`, `/team`, `/trigger`, the `scores=` and
//! `team=` selector options and `/execute`'s score parts, run on a
//! headless [`Server`] with the world's scoreboard. Messages come from the
//! 26.3 client's `en_us.json`; see
//! `docs/verification/2026-12-04-v1.5-track-2-scoreboards.md`.
use glam::DVec3;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{PlayerRef, Reply, Server};
use voxelcraft::entity::PlayerId;
use voxelcraft::rules::GameRules;
use voxelcraft::scoreboard::{Scoreboard, Tracked};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::stats::Custom;
use voxelcraft::world::terrain::Dimension;

/// A host "Ada" and players "Bo" and "Cy", with no level loaded.
struct Game {
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    board: Scoreboard,
    level: PermissionLevel,
}

impl Game {
    fn new() -> Self {
        let at = |x: f64| DVec3::new(x, 100.0, 0.0);
        Self {
            rules: GameRules::default(),
            players: vec![
                ("Ada", PlayerSession::new(PlayerId::HOST, at(0.0))),
                ("Bo", PlayerSession::new(PlayerId(1), at(3.0))),
                ("Cy", PlayerSession::new(PlayerId(2), at(6.0))),
            ],
            board: Scoreboard::default(),
            level: PermissionLevel::Owners,
        }
    }

    fn run_as(&mut self, player: usize, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let mut server = Server::new(players.collect(), Dimension::Overworld, Vec::new(), &self.rules, 7);
        server.scoreboard = Some(&mut self.board);
        server.run(player, self.level, line)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run_as(0, line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run_as(0, line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    fn value(&self, holder: &str, objective: &str) -> Option<i32> {
        self.board.score(holder, objective).map(|s| s.value)
    }

    fn track(&mut self) {
        let players: Vec<Tracked> = self.players.iter().map(|(name, s)| Tracked { name, session: s }).collect();
        self.board.track(&players);
    }
}

#[test]
fn objectives_follow_java_syntax_and_messages() {
    let mut g = Game::new();
    assert_eq!(g.ok("scoreboard objectives list"), "There are no objectives");
    assert_eq!(g.ok("scoreboard objectives add kills totalKillCount"), "Created new objective [kills]");
    assert_eq!(g.ok("scoreboard objectives add hp health \"Health\""), "Created new objective [Health]");
    assert_eq!(g.err("scoreboard objectives add kills dummy"), "An objective already exists by that name");
    assert_eq!(g.err("scoreboard objectives add x nope"), "Unknown criterion 'nope'");
    assert_eq!(
        g.ok("scoreboard objectives add mined minecraft.mined:minecraft.stone"),
        "Created new objective [mined]"
    );
    assert_eq!(g.ok("scoreboard objectives list"), "There are 3 objective(s): [kills], [Health], [mined]");
    assert_eq!(g.run_as(0, "scoreboard objectives list").errors.len(), 0);
    assert_eq!(
        g.ok("scoreboard objectives modify kills displayname \"Kills\""),
        "Changed the display name of kills to [Kills]"
    );
    // Unchanged values say nothing, as Java's.
    assert_eq!(g.ok("scoreboard objectives modify kills displayname \"Kills\""), "");
    assert_eq!(
        g.ok("scoreboard objectives modify hp rendertype integer"),
        "Changed the render type of objective [Health]"
    );
    assert_eq!(g.ok("scoreboard objectives modify hp rendertype integer"), "");
    assert_eq!(
        g.ok("scoreboard objectives modify kills displayautoupdate true"),
        "Enabled display auto-update for objective kills"
    );
    assert_eq!(
        g.ok("scoreboard objectives modify kills numberformat styled {\"color\":\"gold\"}"),
        "Changed default number format of objective kills"
    );
    assert_eq!(
        g.ok("scoreboard objectives modify kills numberformat"),
        "Cleared default number format of objective kills"
    );
    assert_eq!(
        g.ok("scoreboard objectives setdisplay sidebar kills"),
        "Set display slot sidebar to show objective Kills"
    );
    assert_eq!(
        g.err("scoreboard objectives setdisplay sidebar kills"),
        "Nothing changed. That display slot is already showing that objective"
    );
    assert_eq!(
        g.err("scoreboard objectives setdisplay sidebar.team.pink kills"),
        "Unknown display slot 'sidebar.team.pink'"
    );
    assert_eq!(
        g.ok("scoreboard objectives setdisplay sidebar.team.red mined"),
        "Set display slot sidebar.team.red to show objective mined"
    );
    assert_eq!(
        g.err("scoreboard objectives setdisplay below_name"),
        "Nothing changed. That display slot is already empty"
    );
    assert_eq!(g.err("scoreboard objectives remove nothing"), "Unknown scoreboard objective 'nothing'");
    assert_eq!(g.ok("scoreboard objectives remove kills"), "Removed objective [Kills]");
    assert_eq!(g.board.display(voxelcraft::scoreboard::DisplaySlot::Sidebar), None);
    // Gamemasters only; `/trigger` is for everyone.
    g.level = PermissionLevel::All;
    assert!(g.err("scoreboard objectives list").starts_with("Unknown or incomplete command"));
    assert!(g.err("team list").starts_with("Unknown or incomplete command"));
    assert_eq!(g.err("trigger mined"), "You can only trigger objectives that are 'trigger' type");
}

#[test]
fn player_scores_set_add_and_operate_as_java_ints() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard objectives add b dummy");
    g.ok("scoreboard objectives add hp health");
    assert_eq!(g.ok("scoreboard players set Ada a 5"), "Set [a] for Ada to 5");
    // `NON_ZERO`: a zero counts no one.
    assert_eq!(g.ok("scoreboard players set @a b 0"), "Set [b] for 0 entities to 0");
    assert_eq!(g.ok("scoreboard players add #fake a 2147483647"), "Added 2147483647 to [a] for #fake (now 2147483647)");
    assert_eq!(g.ok("scoreboard players add #fake a 1"), "Added 1 to [a] for #fake (now -2147483648)");
    assert_eq!(g.ok("scoreboard players remove @a a 3"), "Removed 3 from [a] for 3 entities");
    assert_eq!(g.err("scoreboard players add Ada a -1"), "Integer must not be less than 0: found -1");
    assert_eq!(g.err("scoreboard players set Ada hp 3"), "Scoreboard objective 'hp' is read-only");
    assert_eq!(g.ok("scoreboard players get Ada a"), "Ada has 2 [a]");
    assert_eq!(g.err("scoreboard players get Nobody a"), "Can't get value of a for Nobody; none is set");
    assert_eq!(g.err("scoreboard players get * a"), "No relevant score holders could be found");
    assert_eq!(g.run_as(0, "scoreboard players get Ada a").errors.len(), 0);
    // `%=` takes the divisor's sign (`Math.floorMod`), `/=` floors.
    for (a, op, b, want) in [
        (-7, "%=", 3, 2),
        (7, "%=", -3, -2),
        (-7, "/=", 2, -4),
        (i32::MIN, "/=", -1, i32::MIN),
        (5, "<", 3, 3),
        (5, ">", 9, 9),
        (6, "*=", -2, -12),
        (1, "=", 8, 8),
    ] {
        g.ok(&format!("scoreboard players set x a {a}"));
        g.ok(&format!("scoreboard players set y b {b}"));
        assert_eq!(g.ok(&format!("scoreboard players operation x a {op} y b")), format!("Set [a] for x to {want}"));
    }
    g.ok("scoreboard players set y b 0");
    assert_eq!(g.err("scoreboard players operation x a %= y b"), "Cannot divide by zero");
    assert_eq!(g.err("scoreboard players operation x a ^= y b"), "Invalid operation");
    // `><` swaps, with a holder that had no score made 0; with itself it stays.
    g.ok("scoreboard players set x a 4");
    assert_eq!(g.ok("scoreboard players operation x a >< new b"), "Set [a] for x to 0");
    assert_eq!((g.value("x", "a"), g.value("new", "b")), (Some(0), Some(4)));
    assert_eq!(g.ok("scoreboard players operation new b >< new b"), "Set [b] for new to 4");
    // A read-only source fails the swap after the target changed, as Java's.
    g.ok("scoreboard players set x a 5");
    assert_eq!(
        g.err("scoreboard players operation x a >< new hp"),
        "An unexpected error occurred trying to execute that command"
    );
    assert_eq!((g.value("x", "a"), g.value("new", "hp")), (Some(0), Some(0)));
    // Several sources apply in turn.
    g.ok("scoreboard players set Bo b 10");
    g.ok("scoreboard players set Cy b 20");
    g.ok("scoreboard players set Ada a 1");
    g.ok("scoreboard players operation Ada a += @a[name=!Ada] b");
    assert_eq!(g.value("Ada", "a"), Some(31));
    assert_eq!(g.ok("scoreboard players list Ada"), "Ada has 2 score(s):\n[a]: 31\n[b]: 0");
    assert_eq!(g.ok("scoreboard players list"), "There are 7 tracked entity/entities: #fake, Ada, Bo, Cy, new, x, y");
    assert_eq!(g.ok("scoreboard players reset * a"), "Reset [a] for 7 entities");
    assert_eq!(g.ok("scoreboard players reset Bo"), "Reset all scores for Bo");
    assert_eq!(g.ok("scoreboard players list Bo"), "Bo has no scores to show");
    assert_eq!(g.ok("scoreboard players display name Cy b \"Sea\""), "Changed display name to Sea for Cy in [b]");
    assert_eq!(g.board.score("Cy", "b").unwrap().display.as_deref(), Some("Sea"));
    assert_eq!(g.ok("scoreboard players display numberformat Cy b blank"), "Changed number format for Cy in [b]");
}

#[test]
fn triggers_need_enabling_each_time() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add t trigger");
    g.level = PermissionLevel::All;
    assert_eq!(g.err("trigger t"), "You cannot trigger this objective yet");
    g.level = PermissionLevel::Owners;
    assert_eq!(g.ok("scoreboard players enable Ada t"), "Enabled trigger [t] for Ada");
    assert_eq!(g.err("scoreboard players enable Ada t"), "Nothing changed. That trigger is already enabled");
    g.ok("scoreboard objectives add d dummy");
    assert_eq!(g.err("scoreboard players enable Ada d"), "Enable only works on trigger-objectives");
    g.level = PermissionLevel::All;
    assert_eq!(g.ok("trigger t"), "Triggered [t]");
    assert_eq!(g.err("trigger t"), "You cannot trigger this objective yet");
    g.level = PermissionLevel::Owners;
    g.ok("scoreboard players enable @a t");
    g.level = PermissionLevel::All;
    assert_eq!(g.ok("trigger t add 5"), "Triggered [t] (added 5 to value)");
    assert_eq!(g.value("Ada", "t"), Some(6));
    assert_eq!(g.run_as(1, "trigger t set -2").feedback, ["Triggered [t] (set value to -2)"]);
    assert_eq!(g.value("Bo", "t"), Some(-2));
}

#[test]
fn teams_list_join_and_modify() {
    let mut g = Game::new();
    assert_eq!(g.ok("team list"), "There are no teams");
    assert_eq!(g.ok("team add red \"Red Team\""), "Created team [Red Team]");
    assert_eq!(g.err("team add red"), "A team already exists by that name");
    assert_eq!(g.ok("team add blue"), "Created team [blue]");
    assert_eq!(g.err("team join green"), "Unknown team 'green'");
    assert_eq!(g.ok("team join red"), "Added Ada to team [Red Team]");
    // One holder argument per command, as Java's: a second name is a trailing argument.
    assert_eq!(g.err("team join red Bo #ghost"), "Incorrect argument for command");
    assert_eq!(g.ok("team join red Bo"), "Added Bo to team [Red Team]");
    assert_eq!(g.ok("team join red #ghost"), "Added #ghost to team [Red Team]");
    assert_eq!(g.ok("team list red"), "Team [Red Team] has 3 member(s): Ada, Bo, #ghost");
    assert_eq!(g.ok("team modify red color red"), "Updated the color for team [Red Team] to red");
    assert_eq!(g.err("team modify red color red"), "Nothing changed. That team already has that color");
    assert_eq!(g.err("team modify red color pink"), "Unknown color 'pink'");
    assert_eq!(g.err("team modify blue color reset"), "Nothing changed. That team already has that color");
    assert_eq!(g.ok("team modify red friendlyFire false"), "Disabled friendly fire for team [Red Team]");
    assert_eq!(
        g.err("team modify red friendlyFire false"),
        "Nothing changed. Friendly fire is already disabled for that team"
    );
    assert_eq!(
        g.ok("team modify red nametagVisibility hideForOtherTeams"),
        "Nametag visibility for team [Red Team] is now \"Hide for other teams\""
    );
    assert_eq!(
        g.ok("team modify red collisionRule pushOwnTeam"),
        "Collision rule for team [Red Team] is now \"Push own team\""
    );
    assert_eq!(
        g.ok("team modify red seeFriendlyInvisibles false"),
        "Team [Red Team] can no longer see invisible teammates"
    );
    assert_eq!(g.ok("team modify red prefix \"<\""), "Team prefix set to <");
    g.ok("team modify red suffix \">\"");
    // A player's name now carries the team's prefix and suffix.
    assert_eq!(g.ok("scoreboard objectives add a dummy"), "Created new objective [a]");
    assert_eq!(g.ok("scoreboard players set Bo a 1"), "Set [a] for <Bo> to 1");
    assert_eq!(g.board.decorated("Bo"), ("<Bo>".to_string(), Some(0xFF5555)));
    // Friendly fire: teammates can't hurt each other; others can.
    assert!(!g.board.can_harm("Ada", "Bo") && g.board.can_harm("Ada", "Cy"));
    assert_eq!(g.ok("team leave Bo"), "Removed Bo from any team");
    assert_eq!(g.ok("team empty red"), "Removed 2 member(s) from team [Red Team]");
    assert_eq!(g.err("team empty red"), "Nothing changed. That team is already empty");
    assert_eq!(g.ok("team remove red"), "Removed team [Red Team]");
    assert_eq!(g.ok("team list"), "There are 1 team(s): [blue]");
}

#[test]
fn selectors_read_teams_and_scores() {
    let mut g = Game::new();
    g.ok("team add red");
    g.ok("team join red Ada");
    g.ok("team join red Bo");
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard players set Ada a 3");
    g.ok("scoreboard players set Bo a 7");
    let count = |g: &mut Game, s: &str| {
        let reply = g.run_as(0, &format!("execute if entity {s}"));
        reply.feedback.first().map_or(0, |l| l.strip_prefix("Test passed. Count: ").unwrap().parse::<i32>().unwrap())
    };
    assert_eq!(count(&mut g, "@a[team=red]"), 2);
    assert_eq!(count(&mut g, "@a[team=!red]"), 1);
    assert_eq!(count(&mut g, "@a[team=]"), 1);
    assert_eq!(count(&mut g, "@a[team=!]"), 2);
    assert_eq!(count(&mut g, "@a[team=blue]"), 0);
    assert_eq!(count(&mut g, "@a[scores={a=5..}]"), 1);
    assert_eq!(count(&mut g, "@a[scores={a=..7}]"), 2);
    assert_eq!(count(&mut g, "@a[scores={a=3,missing=1}]"), 0);
    assert_eq!(count(&mut g, "@a[scores={}]"), 3);
    assert_eq!(g.err("execute if entity @a[scores={a=1},scores={a=2}]"), "Option 'scores' isn't applicable here");
    assert!(g.err("execute if entity @a[scores={a=1]").starts_with("Expected"));
}

#[test]
fn execute_tests_and_stores_scores() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard objectives add b dummy");
    g.ok("scoreboard players set Ada a 3");
    g.ok("scoreboard players set Bo a 5");
    assert_eq!(g.ok("execute if score Ada a < Bo a"), "Test passed");
    assert_eq!(g.err("execute if score Ada a > Bo a"), "Test failed");
    assert_eq!(g.ok("execute if score Ada a matches 1..3"), "Test passed");
    assert_eq!(g.ok("execute unless score Cy a matches ..100"), "Test passed");
    assert_eq!(g.err("execute if score Ada a = Cy a"), "Test failed");
    assert_eq!(g.err("execute if score Ada nope matches 1"), "Unknown scoreboard objective 'nope'");
    // `store result` keeps the command's result, `success` 1 or 0.
    g.ok("execute store result score Cy b run scoreboard players get Bo a");
    assert_eq!(g.value("Cy", "b"), Some(5));
    g.ok("execute store result score @a b if entity @a");
    assert_eq!((g.value("Ada", "b"), g.value("Bo", "b")), (Some(3), Some(3)));
    let reply = g.run_as(0, "execute store success score Ada b run scoreboard players get Nobody a");
    assert_eq!(reply.errors, ["Can't get value of a for Nobody; none is set"]);
    assert_eq!(g.value("Ada", "b"), Some(0));
    g.ok("execute as @a store result score @s a run scoreboard players add @s b 2");
    // Cy's b was 3 from the store above: the added score is 5.
    assert_eq!((g.value("Ada", "a"), g.value("Cy", "a")), (Some(2), Some(5)));
    assert_eq!(
        g.ok("execute store success score #done b run scoreboard players set #x a 0"),
        "Set [a] for 0 entities to 0"
    );
    assert_eq!(g.value("#done", "b"), Some(1));
    // Track 3's targets go through the same chain; this view has no storage.
    assert_eq!(g.err("execute store result storage a b int 1 run say a"), "Command storage isn't available here");
}

#[test]
fn criteria_scores_follow_the_game() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add deaths deathCount");
    g.ok("scoreboard objectives add food food");
    g.ok("scoreboard objectives add jumps minecraft.custom:minecraft.jump");
    g.track();
    assert_eq!(g.value("Bo", "food"), Some(20));
    g.players[1].1.stats.award(Custom::Deaths);
    g.players[1].1.stats.add(Custom::Jump, 4);
    g.players[1].1.vitals.hunger.food = 6.0;
    g.track();
    assert_eq!((g.value("Bo", "deaths"), g.value("Bo", "jumps"), g.value("Bo", "food")), (Some(1), Some(4), Some(6)));
    assert_eq!(g.value("Ada", "deaths"), None);
    // Commands can still change a criterion's score that isn't read-only.
    assert_eq!(g.ok("scoreboard players set Bo deaths 0"), "Set [deaths] for 0 entities to 0");
    assert_eq!(g.err("scoreboard players set Bo food 1"), "Scoreboard objective 'food' is read-only");
}

#[test]
fn the_scoreboard_saves_with_commands_changes() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add a dummy \"Points\"");
    g.ok("scoreboard objectives setdisplay list a");
    g.ok("scoreboard players set @a a 9");
    g.ok("team add red");
    g.ok("team join red Bo");
    g.ok("team modify red deathMessageVisibility hideForOwnTeam");
    let text = g.board.to_json().to_string();
    let back = Scoreboard::from_json(&serde_json::from_str(&text).unwrap());
    assert_eq!(back, g.board);
    g.board = back;
    assert_eq!(g.ok("scoreboard players get Cy a"), "Cy has 9 [Points]");
    assert_eq!(g.ok("team list red"), "Team [red] has 1 member(s): Bo");
}
