use serde_json::json;

use super::*;
use crate::entity::PlayerId;

#[test]
fn criteria_read_as_java_names_them() {
    let stone = Criterion::from_name("minecraft.mined:minecraft.stone").unwrap();
    assert_eq!(stone.name(), "minecraft.mined:minecraft.stone");
    // `Identifier.bySeparator`: no namespace means minecraft's.
    assert_eq!(Criterion::from_name("mined:stone"), Some(stone));
    assert_eq!(
        Criterion::from_name("minecraft.custom:minecraft.jump").unwrap().name(),
        "minecraft.custom:minecraft.jump"
    );
    assert_eq!(Criterion::from_name("killed:zombie").unwrap().name(), "minecraft.killed:minecraft.zombie");
    for name in custom_criteria() {
        assert_eq!(Criterion::from_name(&name).map(Criterion::name), Some(name.clone()), "{name}");
    }
    for bad in ["", "foo", "teamkill.pink", "mined:nothing", "other.mined:stone", "minecraft.mined"] {
        assert_eq!(Criterion::from_name(bad), None, "{bad}");
    }
    assert!(Criterion::Health.read_only() && Criterion::Level.read_only() && Criterion::Xp.read_only());
    assert!(!Criterion::Dummy.read_only() && !stone.read_only() && !Criterion::DeathCount.read_only());
    assert_eq!(Criterion::Health.default_render(), RenderType::Hearts);
    assert_eq!(DisplaySlot::from_name("sidebar.team.dark_aqua"), Some(DisplaySlot::Team(TeamColor::DarkAqua)));
    assert_eq!(DisplaySlot::all().count(), DisplaySlot::COUNT);
    assert!(DisplaySlot::all().enumerate().all(|(i, s)| s.index() == i));
}

#[test]
fn teams_decide_harm_allies_and_pushing() {
    let mut b = Scoreboard::default();
    b.add_team("red").friendly_fire = false;
    b.add_team("blue");
    b.join("Ada", "red");
    b.join("Bo", "red");
    b.join("Cy", "blue");
    assert!(!b.can_harm("Ada", "Bo") && b.can_harm("Ada", "Cy") && b.can_harm("Dee", "Ada"));
    assert!(b.allied("Ada", "Bo") && !b.allied("Ada", "Cy") && !b.allied("Dee", "Eve"));
    // Rejoining the same team takes them back (Java's set lost them first).
    assert!(b.join("Ada", "red") && b.team("red").unwrap().members == ["Bo", "Ada"]);
    assert!(b.leave("Ada") && !b.leave("Ada"));
    // `pushableBy`, against an entity on no team.
    for (rule, pushes) in [
        (CollisionRule::Always, true),
        (CollisionRule::Never, false),
        (CollisionRule::PushOtherTeams, false),
        (CollisionRule::PushOwnTeam, true),
    ] {
        b.team_mut("blue").unwrap().collision = rule;
        assert_eq!(b.pushes(Some("Cy"), None), pushes, "{rule:?}");
        assert_eq!(b.pushes(None, Some("Cy")), pushes, "{rule:?}");
    }
    b.team_mut("red").unwrap().collision = CollisionRule::PushOwnTeam;
    b.join("Ada", "red");
    assert!(!b.pushes(Some("Ada"), Some("Bo")));
    b.team_mut("red").unwrap().collision = CollisionRule::PushOtherTeams;
    assert!(b.pushes(Some("Ada"), Some("Bo")) && !b.pushes(Some("Ada"), Some("Cy")));
    let red = b.team_mut("red").unwrap();
    (red.prefix, red.suffix, red.color) = ("[R] ".into(), "!".into(), Some(TeamColor::Red));
    assert_eq!(b.decorated("Ada"), ("[R] Ada!".to_string(), Some(0xFF5555)));
    b.remove_team("red");
    assert_eq!(b.team_of("Ada"), None);
}

#[test]
fn the_scoreboard_survives_a_save() {
    let mut b = Scoreboard::default();
    b.add_objective("kills", Criterion::TotalKillCount, "Kills");
    b.add_objective("mined", Criterion::from_name("mined:stone").unwrap(), "Stone");
    b.objective_mut("kills").unwrap().format = Some(NumberFormat::Fixed("lots".into()));
    b.objective_mut("mined").unwrap().auto_update = true;
    b.set("Ada", "kills", -7, None);
    b.set("#fake", "mined", i32::MAX, None);
    let score = b.entry("Ada", "mined");
    (score.locked, score.display, score.format) =
        (false, Some("Miner".into()), Some(NumberFormat::colored(Some(0x123456))));
    b.set_display(DisplaySlot::Team(TeamColor::Gold), Some("kills"));
    let t = b.add_team("gold");
    (t.color, t.name_tags, t.collision, t.see_friendly_invisibles) =
        (Some(TeamColor::Gold), Visibility::HideForOwnTeam, CollisionRule::Never, false);
    b.join("Ada", "gold");
    let text = b.to_json().to_string();
    let back = Scoreboard::from_json(&serde_json::from_str(&text).unwrap());
    assert_eq!(back, b);
    assert_eq!(back.score("Ada", "kills").map(|s| (s.value, s.locked)), Some((-7, true)));
    // An older save has none; a score of an objective that isn't there is
    // left out, as Java logs and drops it.
    assert!(Scoreboard::from_json(&json!({})).is_empty());
    let odd = json!({"PlayerScores": [{"Name": "Ada", "Objective": "gone", "Score": 3}],
        "Objectives": [{"Name": "x", "CriteriaName": "nonsense"}, {"Name": "y", "DisplayName": "Why"}]});
    let odd = Scoreboard::from_json(&odd);
    assert!(odd.holders().is_empty());
    assert_eq!(
        odd.objectives().iter().map(|o| (o.name.as_str(), o.criterion)).collect::<Vec<_>>(),
        [("y", Criterion::Dummy)]
    );
    // A guest's view keeps the displayed objective and the teams only.
    let view = b.display_view();
    assert_eq!(view.objectives().len(), 1);
    assert_eq!(view.teams(), b.teams());
}

#[test]
fn criteria_follow_the_players() {
    let mut b = Scoreboard::default();
    for (name, c) in [
        ("hp", "health"),
        ("food", "food"),
        ("lvl", "level"),
        ("deaths", "deathCount"),
        ("kills", "totalKillCount"),
        ("stone", "minecraft.mined:minecraft.stone"),
        ("jumps", "minecraft.custom:minecraft.jump"),
    ] {
        b.add_objective(name, Criterion::from_name(c).unwrap(), name);
    }
    let mut s = PlayerSession::new(PlayerId::HOST, glam::DVec3::ZERO);
    let stone = Type::Mined.find("stone").unwrap();
    // What was counted before the objectives saw the player isn't a score.
    s.stats.add(Custom::Jump, 5);
    let track = |b: &mut Scoreboard, s: &PlayerSession| b.track(&[Tracked { name: "Ada", session: s }]);
    track(&mut b, &s);
    let value = |b: &Scoreboard, o: &str| b.score("Ada", o).map(|s| s.value);
    assert_eq!((value(&b, "hp"), value(&b, "food"), value(&b, "lvl")), (Some(20), Some(20), Some(0)));
    assert_eq!((value(&b, "jumps"), value(&b, "deaths")), (None, None));
    s.vitals.health = 13.2;
    s.vitals.xp.level = 4;
    s.stats.add(Custom::Jump, 2);
    s.stats.award(Custom::Deaths);
    s.stats.add(Custom::MobKills, 3);
    s.stats.count(Type::Mined, Some(stone), 9);
    track(&mut b, &s);
    assert_eq!((value(&b, "hp"), value(&b, "lvl"), value(&b, "jumps")), (Some(14), Some(4), Some(2)));
    assert_eq!((value(&b, "deaths"), value(&b, "kills"), value(&b, "stone")), (Some(1), Some(3), Some(9)));
    // A health score a command reset stays away until the health changes.
    b.reset("Ada", "hp");
    track(&mut b, &s);
    assert_eq!(value(&b, "hp"), None);
    s.vitals.health = 10.0;
    track(&mut b, &s);
    assert_eq!(value(&b, "hp"), Some(10));
    // A statistic set back resets its scores, then counts again.
    s.stats = Stats::parse("");
    s.stats.add(Custom::Jump, 1);
    track(&mut b, &s);
    assert_eq!(value(&b, "jumps"), Some(1));
}

/// v1.6 Track 5: a new objective doesn't take what the others with its
/// criterion gained before it existed, nor wipe it from them.
#[test]
fn adding_an_objective_keeps_the_others_counts() {
    let mut b = Scoreboard::default();
    let jump = Criterion::from_name("minecraft.custom:minecraft.jump").unwrap();
    b.add_objective("jumps", jump, "jumps");
    let mut s = PlayerSession::new(PlayerId::HOST, glam::DVec3::ZERO);
    let track = |b: &mut Scoreboard, s: &PlayerSession| b.track(&[Tracked { name: "Ada", session: s }]);
    track(&mut b, &s);
    let value = |b: &Scoreboard, o: &str| b.score("Ada", o).map(|s| s.value);
    // Three jumps, then the second objective, in one tick.
    s.stats.add(Custom::Jump, 3);
    b.add_objective("more", jump, "more");
    track(&mut b, &s);
    assert_eq!((value(&b, "jumps"), value(&b, "more")), (Some(3), None));
    s.stats.add(Custom::Jump, 1);
    track(&mut b, &s);
    assert_eq!((value(&b, "jumps"), value(&b, "more")), (Some(4), Some(1)));
}

/// v1.6 Track 5: the change a player leaves with still scores (Java's
/// `awardStat` scores at once).
#[test]
fn a_leaving_player_keeps_its_last_change() {
    let mut b = Scoreboard::default();
    b.add_objective("quits", Criterion::from_name("minecraft.custom:minecraft.leave_game").unwrap(), "quits");
    let mut s = PlayerSession::new(PlayerId::HOST, glam::DVec3::ZERO);
    b.track(&[Tracked { name: "Ada", session: &s }]);
    s.stats.award(Custom::LeaveGame);
    b.track_leaving("Ada", &[Tracked { name: "Ada", session: &s }]);
    assert_eq!(b.score("Ada", "quits").map(|s| s.value), Some(1));
    // Not watched any more: back in play, the count so far is no score.
    b.track(&[Tracked { name: "Ada", session: &s }]);
    assert_eq!(b.score("Ada", "quits").map(|s| s.value), Some(1));
}

/// v1.6 Track 5: a death the player respawned from before the criteria's
/// tick still credits its killer's team kill.
#[test]
fn a_respawn_at_once_keeps_the_kill_credit() {
    let mut b = Scoreboard::default();
    b.add_team("red").color = Some(TeamColor::Red);
    b.join("Ada", "red");
    b.add_objective("reds", Criterion::from_name("teamkill.red").unwrap(), "reds");
    let mut ada = PlayerSession::new(PlayerId::HOST, glam::DVec3::ZERO);
    let bob = PlayerSession::new(PlayerId(2), glam::DVec3::X);
    b.track(&[Tracked { name: "Ada", session: &ada }, Tracked { name: "Bob", session: &bob }]);
    let cause = crate::simulation::damage::Cause::GENERIC_KILL.credited(Some(PlayerId(2)));
    ada.vitals.damage(f32::MAX, cause, false);
    ada.stats.award(Custom::Deaths);
    ada.respawn(glam::DVec3::ZERO, 0.0, false);
    b.track(&[Tracked { name: "Ada", session: &ada }, Tracked { name: "Bob", session: &bob }]);
    assert_eq!(b.score("Bob", "reds").map(|s| s.value), Some(1));
}
