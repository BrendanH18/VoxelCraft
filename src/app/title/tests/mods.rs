//! v1.13 Track 9: a world opened without a mod it was saved with, or with
//! another major version of it, asks first.

use serde_json::{Value, json};
use voxelcraft::mods::world::{Absent, absent};

use super::*;
use crate::app::mods::missing::{MissingMods, mark};

/// Mods: `here` 1.4.0 loads, `new` is 2.0.0, `off` is turned off and
/// `broken` is refused. A world for each way a mod can be, and more.
fn fixture(name: &str) -> Host {
    let mut host = Host::new(name);
    host.put_mod("here", json!({"version": "1.4.0"}));
    host.put_mod("new", json!({"version": "2.0.0"}));
    host.put_mod("off", json!({}));
    host.put_mod("broken", json!({"requires": {"nowhere": "1.0.0"}}));
    std::fs::write(host.root.join("mods.json"), r#"{"off": ["off"]}"#).unwrap();
    host.launch_mods();
    host.world("plain", "name=W\nversion=0.10.0\n", 1);
    host.world("none", "name=W\nmods=[]\n", 1);
    for id in ["here", "new", "off", "broken", "gone"] {
        host.world(id, &format!("name=W\nmods={}\nweather=clear\n", saved(&[id])), 1);
    }
    host.world("all", &format!("name=W\nmods={}\n", saved(&["gone", "here", "new", "off", "broken"])), 1);
    host
}

fn saved(ids: &[&str]) -> Value {
    ids.iter().map(|id| json!({"id": id, "name": id.to_uppercase(), "version": "1.2.3"})).collect()
}

fn away(host: &Host, dir: &str) -> Vec<Absent> {
    absent(&host.mods, &worlds::summary(&host.saves, dir).unwrap().mods)
}

/// Opens a world as the list does.
fn open(host: &Host, dir: &str) -> (Stack<Host>, Option<Action>) {
    let mut stack = stack_at(host);
    let out = stack.run(select::open(host, dir, Default::default()));
    (stack, out)
}

fn record(host: &Host, dir: &str) -> Value {
    serde_json::from_str(&host.level(dir).props["mods"]).unwrap()
}

#[test]
fn only_a_world_without_its_mods_asks() {
    let mut host = fixture("mods-ask");
    for dir in ["plain", "none", "here"] {
        assert_eq!(played(open(&host, dir).1).expect(dir).0, dir);
        assert!(!asks_first(&host.saves, dir, &host.mods), "{dir}");
        assert_eq!(mark(&away(&host, dir)), None);
    }
    for (dir, word, line) in [
        ("new", "Mods changed", "NEW 1.2.3 is now 2.0.0"),
        ("off", "Mods missing", "OFF 1.2.3 is turned off"),
        ("broken", "Mods missing", "BROKEN 1.2.3 couldn't be loaded"),
        ("gone", "Mods missing", "GONE 1.2.3 isn't installed"),
    ] {
        assert!(asks_first(&host.saves, dir, &host.mods), "{dir}");
        assert_eq!(mark(&away(&host, dir)), Some((word, line.to_owned())));
        let before = std::fs::read(host.saves.join(dir).join("level.txt")).unwrap();
        // Enter pressed twice doesn't answer the question: Cancel has it.
        let (mut stack, out) = open(&host, dir);
        assert!(out.is_none() && stack.depth() == 3, "{dir}");
        assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
        assert_eq!(stack.depth(), 2);
        // Open Anyway, by controller: up from Cancel.
        let (mut stack, _) = open(&host, dir);
        let anyway = buttons(&stack, &host)[1].0;
        assert_eq!(played(click(&mut stack, &mut host, anyway)).unwrap().0, dir);
        assert_eq!(std::fs::read(host.saves.join(dir).join("level.txt")).unwrap(), before, "nothing is written");
    }
    let (word, lines) = mark(&away(&host, "all")).unwrap();
    assert_eq!((word, lines.lines().count()), ("Mods missing", 4));
    // With `--no-mods` even the loaded one is away.
    host.mods = Default::default();
    assert!(asks_first(&host.saves, "here", &host.mods) && !asks_first(&host.saves, "plain", &host.mods));
}

#[test]
fn back_up_and_open_makes_the_games_backup_first() {
    let mut host = fixture("mods-backup");
    let (mut stack, _) = open(&host, "gone");
    let backup = buttons(&stack, &host)[0].0;
    assert!(click(&mut stack, &mut host, backup).is_none());
    assert_eq!(played(tick_until(&mut stack, &mut host, |_, _| false)).unwrap().0, "gone");
    assert_eq!(host_backups(&host), 1);
    // No backup, no opening.
    std::fs::remove_dir_all(host.root.join("backups")).unwrap();
    std::fs::write(host.root.join("backups"), "in the way").unwrap();
    let (mut stack, _) = open(&host, "gone");
    click(&mut stack, &mut host, backup);
    assert!(tick_until(&mut stack, &mut host, |s, h| s.peek(h, SIZE).0.slots.len() == 1).is_none());
    key(&mut stack, &mut host, KeyCode::Escape);
    assert_eq!(stack.depth(), 2, "back at the list, as after the other question");
}

#[test]
fn once_known_the_question_can_be_stopped() {
    let mut host = fixture("mods-settle");
    let line = r#"[{"id":"gone","name":"Gone","version":"1.2.3","missing":true},{"id":"here","name":"Here","version":"1.2.3"}]"#;
    host.world("known", &format!("name=W\nmods={line}\nweather=clear\nversion=0.10.0\n"), 1);
    let before = host.level("known").props;
    // The first time there are three answers, now four.
    assert_eq!(buttons(&open(&host, "gone").0, &host).len(), 3);
    let (mut stack, _) = open(&host, "known");
    let all = buttons(&stack, &host);
    assert_eq!(all.len(), 4);
    assert_eq!(played(click(&mut stack, &mut host, all[2].0)).unwrap().0, "known");
    assert_eq!(
        record(&host, "known")[0],
        json!({"id": "gone", "name": "Gone", "version": "1.2.3", "missing": true, "ask": false})
    );
    let mut after = host.level("known").props;
    after.insert("mods".into(), before["mods"].clone());
    assert_eq!(after, before, "the rest of the file is as it was");
    // It opens straight away from now on, still marked in the list.
    assert!(played(open(&host, "known").1).is_some());
    assert!(!asks_first(&host.saves, "known", &host.mods));
    assert_eq!(mark(&away(&host, "known")).unwrap().0, "Mods missing");
    // Another mod going away asks again.
    host.mods = Default::default();
    assert!(asks_first(&host.saves, "known", &host.mods));
}

#[test]
fn an_answer_that_cant_be_kept_opens_nothing() {
    let mut host = fixture("mods-settle-fails");
    let line = r#"[{"id":"gone","name":"Gone","version":"1.2.3","missing":true}]"#;
    host.world("known", &format!("name=W\nmods={line}\n"), 1);
    let (mut stack, _) = open(&host, "known");
    let file = host.saves.join("known/level.txt");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let settle = buttons(&stack, &host)[2].0;
    assert!(click(&mut stack, &mut host, settle).is_none());
    assert_eq!(stack.depth(), 4, "a notice says why");
}

#[test]
fn the_other_questions_come_first() {
    let mut host = fixture("mods-order");
    let mods = saved(&["gone"]);
    host.world("both", &format!("name=W\nmods={mods}\nversion=99.0.0\n"), 1);
    let (mut stack, _) = open(&host, "both");
    let skip = buttons(&stack, &host)[1].0;
    assert!(click(&mut stack, &mut host, skip).is_none(), "the mods are asked about next");
    assert_eq!(stack.depth(), 3);
    let anyway = buttons(&stack, &host)[1].0;
    assert_eq!(played(click(&mut stack, &mut host, anyway)).unwrap().0, "both");
    // After a restored level file too, whose mods are read then.
    let dir = host.world("hurt", "name=W\n", 1);
    std::fs::rename(dir.join("level.txt"), dir.join("level.txt_old")).unwrap();
    std::fs::write(dir.join("level.txt"), "seed=-1\n").unwrap();
    std::fs::write(dir.join("level.txt_old"), format!("seed=4\nname=W\nmods={mods}\n")).unwrap();
    let (mut stack, _) = open(&host, "hurt");
    let restore = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, restore);
    tick_until(&mut stack, &mut host, |_, h| h.level_is_read("hurt"));
    let go_on = buttons(&stack, &host)[0].0;
    assert!(click(&mut stack, &mut host, go_on).is_none());
    assert_eq!(buttons(&stack, &host).len(), 3, "the question");
}

impl Host {
    fn level_is_read(&self, dir: &str) -> bool {
        Storage::new(self.saves.join(dir)).load_level().is_ok()
    }
}

#[test]
fn restored_newer_world_still_asks_about_missing_mods_after_skipping_backup() {
    let mut host = Host::new("recover-newer-mods");
    host.world("hurt", &format!("version=99.0.0\nmods={}\n", saved(&["gone"])), 1);
    let mut stack = restore_to_backup_prompt(&mut host, "hurt");
    let skip = buttons(&stack, &host)[1].0;
    assert!(click(&mut stack, &mut host, skip).is_none());
    assert_eq!(rows(&stack, &host), 1, "the missing mod");
    let anyway = buttons(&stack, &host)[1].0;
    assert!(matches!(click(&mut stack, &mut host, anyway), Some(Action::Play(dir, None)) if dir == "hurt"));
    assert_eq!(host_backups(&host), 1, "only the pre-restore backup");
}

#[test]
fn the_question_and_the_marked_list_fit_every_window() {
    let mut host = fixture("mods-question-fits");
    let long = "§kA mod with a name nobody would ever \u{1}want to read in a list".repeat(9);
    let many: Vec<Value> = (0..300)
        .map(|i| json!({"id": format!("m_{i}"), "name": format!("{i}{long}"), "version": "4294967295.4294967295.0", "missing": true}))
        .collect();
    host.world("many", &format!("name=W\nmods={}\n", Value::from(many)), 1);
    for dir in ["gone", "new", "all", "many"] {
        fits(&mut host, dir, &|h| Box::new(MissingMods::new(dir, away(h, dir))));
    }
    fits(&mut host, "marked list", &|h| Box::new(SelectWorld::new(h)));
    let (_, lines) = mark(&away(&host, "many")).unwrap();
    assert_eq!(lines.lines().count(), 7);
    assert!(lines.ends_with("and 294 more"));
}
