//! A world's mods against this launch's: what the player is asked about
//! before a world opens without something it was made with, and what
//! `level.txt` keeps of the mods that are away.
//!
//! **The rule for `level.txt`.** `mods` lists this launch's mods as they
//! are, then every other mod the world has had, marked `"missing": true`
//! with the version it was last saved with. Such an entry is never dropped
//! by a save, because the world may still hold the mod's blocks, items,
//! mobs or stored data. It is an ordinary entry again once the mod is back.
//! The question comes each time until the player says to stop, which adds
//! `"ask": false`; a dedicated server doesn't look at that.

use serde_json::Value;

use super::Installed;
use super::manifest::{Version, WorldMod, record_entry};

/// Why a mod of the world isn't there as the world knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    NotInstalled,
    TurnedOff,
    /// It is in the mods folder and couldn't be loaded.
    Refused(String),
    /// It is loaded, in another major version.
    Version(Version),
}

/// A mod of the world that isn't there as the world knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Absent {
    pub saved: WorldMod,
    pub why: Why,
}

impl Absent {
    /// Whether the mod is loaded, though in another major version.
    pub fn is_loaded(&self) -> bool {
        matches!(self.why, Why::Version(_))
    }

    /// One line for a list or the log: "Gems 1.2.0 isn't installed".
    pub fn line(&self) -> String {
        let name = super::listing::plain(&self.saved.name, super::limits::NAME_CHARS);
        let name = if name.is_empty() { self.saved.id.clone() } else { name };
        format!("{name} {}", self.what())
    }

    /// The version and what is wrong, which end [`Absent::line`].
    pub fn what(&self) -> String {
        let why = match &self.why {
            Why::NotInstalled => "isn't installed".into(),
            Why::TurnedOff => "is turned off".into(),
            Why::Refused(_) => "couldn't be loaded".into(),
            Why::Version(now) => format!("is now {now}"),
        };
        format!("{} {why}", self.saved.version)
    }
}

/// The mods of `saved` that aren't loaded now, or are in another major
/// version, in the world's order.
pub fn absent(installed: &Installed, saved: &[WorldMod]) -> Vec<Absent> {
    let why = |s: &WorldMod| {
        if let Some(m) = installed.mods().iter().find(|m| m.id() == s.id) {
            let now = m.manifest().version;
            return (now.major != s.version.major).then_some(Why::Version(now));
        }
        if installed.off().iter().any(|m| m.id == s.id) {
            return Some(Why::TurnedOff);
        }
        let refused = installed.refused().iter().find(|r| r.manifest.as_ref().is_some_and(|m| m.id == s.id));
        Some(refused.map_or(Why::NotInstalled, |r| Why::Refused(r.reason.clone())))
    };
    saved.iter().filter_map(|s| Some(Absent { why: why(s)?, saved: s.clone() })).collect()
}

/// Whether the player is asked before the world opens: about anything they
/// haven't settled.
pub fn asks(absent: &[Absent]) -> bool {
    absent.iter().any(|a| a.is_loaded() || !a.saved.settled)
}

/// Whether the world was already played without all of these, so the player
/// has answered this question before.
pub fn asked_before(absent: &[Absent]) -> bool {
    absent.iter().all(|a| a.saved.missing && !a.is_loaded())
}

fn missing_entry(m: &WorldMod, settled: bool) -> Value {
    let mut entry = record_entry(&m.id, &m.name, m.version);
    entry["missing"] = true.into();
    if settled {
        entry["ask"] = false.into();
    }
    entry
}

/// `level.txt`'s `mods` for a world saved now, which had `saved` when it was
/// opened; `None` for a world that never had a mod.
pub fn record(installed: &Installed, saved: &[WorldMod]) -> Option<String> {
    let loaded = installed.mods().iter().map(|m| m.manifest());
    let away = saved.iter().filter(|s| !installed.mods().iter().any(|m| m.id() == s.id));
    let entries: Vec<Value> = loaded
        .map(|m| record_entry(&m.id, &m.name, m.version))
        .chain(away.map(|s| missing_entry(s, s.settled)))
        .collect();
    (!entries.is_empty()).then(|| Value::Array(entries).to_string())
}

/// `level.txt`'s `mods` once the player has said not to ask about the ones
/// that are away again. The rest stays as it is.
pub fn settle(installed: &Installed, saved: &[WorldMod]) -> String {
    let away = absent(installed, saved);
    let entry = |s: &WorldMod| {
        if away.iter().any(|a| a.saved.id == s.id && !a.is_loaded()) {
            missing_entry(s, true)
        } else {
            record_entry(&s.id, &s.name, s.version)
        }
    };
    Value::Array(saved.iter().map(entry).collect()).to_string()
}

#[cfg(test)]
mod tests {
    use super::super::manifest::read_world_record;
    use super::super::tests::Folder;
    use super::super::{Installed, Switches};
    use super::*;
    use serde_json::json;

    fn saved(entries: Value) -> Vec<WorldMod> {
        read_world_record(&entries.to_string())
    }

    /// Fixture: `here` 1.0.0 loads, `new` is 2.0.0, `off` is turned off,
    /// `broken` is refused.
    fn installed(name: &str) -> (Folder, Installed) {
        let f = Folder::new(name);
        f.add("here", json!({})).add("new", json!({"version": "2.0.0"})).add("off", json!({}));
        f.add("broken", json!({"requires": {"nowhere": "1.0.0"}}));
        Switches::load(&f.mods()).set("off", false).unwrap();
        let installed = f.load();
        (f, installed)
    }

    #[test]
    fn each_way_a_mod_can_be_away_is_told_apart() {
        let (_f, installed) = installed("world-away");
        let world = saved(json!([
            {"id": "here", "name": "Here", "version": "1.7.3"},
            {"id": "new", "name": "New", "version": "1.0.0"},
            {"id": "off", "name": "Off", "version": "1.0.0"},
            {"id": "broken", "name": "Broken", "version": "1.0.0"},
            {"id": "gone", "name": "§cGone\u{202e}", "version": "0.1.0"},
        ]));
        let away = absent(&installed, &world);
        let lines: Vec<String> = away.iter().map(Absent::line).collect();
        assert_eq!(
            lines,
            [
                "New 1.0.0 is now 2.0.0",
                "Off 1.0.0 is turned off",
                "Broken 1.0.0 couldn't be loaded",
                "Gone 0.1.0 isn't installed"
            ]
        );
        assert!(matches!(&away[2].why, Why::Refused(r) if r.contains("nowhere")));
        assert!(asks(&away) && !asked_before(&away));
        // Another minor version of the same major one is no reason to ask,
        // newer or older, and neither is a world without mods.
        assert!(absent(&installed, &world[..1]).is_empty());
        assert!(!asks(&absent(&installed, &[])));
        // With `--no-mods` every one of them is away.
        assert_eq!(absent(&Installed::none(), &world).len(), 5);
    }

    #[test]
    fn a_save_keeps_the_mods_that_are_away() {
        let (f, installed) = installed("world-keeps");
        let first = record(&installed, &[]).unwrap();
        assert_eq!(
            first,
            r#"[{"id":"here","name":"here","version":"1.0.0"},{"id":"new","name":"new","version":"2.0.0"}]"#
        );
        // Saved without any: both stay, marked. Again: nothing changes.
        let none = Installed::none();
        let second = record(&none, &read_world_record(&first)).unwrap();
        let again = read_world_record(&second);
        assert!(again.iter().all(|m| m.missing && !m.settled));
        assert_eq!(again.iter().map(|m| m.version.to_string()).collect::<Vec<_>>(), ["1.0.0", "2.0.0"]);
        assert_eq!(record(&none, &again).unwrap(), second);
        let away = absent(&none, &again);
        assert!(asks(&away) && asked_before(&away), "asked again, and known");
        // Back again: the entries are what they were.
        assert_eq!(record(&f.load(), &again).unwrap(), first);
        // One back and one still away.
        Switches::load(&f.mods()).set("new", false).unwrap();
        let some = read_world_record(&record(&f.load(), &again).unwrap());
        assert_eq!(
            some.iter().map(|m| (m.id.as_str(), m.missing)).collect::<Vec<_>>(),
            [("here", false), ("new", true)]
        );
        assert_eq!(record(&none, &[]), None, "no mods and none before");
    }

    #[test]
    fn the_player_can_stop_the_question_until_something_else_is_away() {
        let (_f, installed) = installed("world-settled");
        let world = saved(json!([
            {"id": "here", "name": "Here", "version": "1.0.0"},
            {"id": "gone", "name": "Gone", "version": "0.1.0", "missing": true},
        ]));
        let settled = read_world_record(&settle(&installed, &world));
        assert!(!settled[0].settled && !settled[0].missing && settled[1].settled && settled[1].missing);
        assert!(!asks(&absent(&installed, &settled)));
        // It lasts through saves.
        let later = read_world_record(&record(&installed, &settled).unwrap());
        assert!(!asks(&absent(&installed, &later)));
        // Without `here` too there is something new to ask about.
        assert!(asks(&absent(&Installed::none(), &later)));
        // A new major version asks whatever was said before.
        let other = saved(json!([{"id": "new", "name": "New", "version": "1.0.0", "missing": true, "ask": false}]));
        assert!(asks(&absent(&installed, &other)));
    }

    #[test]
    fn a_hostile_record_is_bounded() {
        let many: Vec<Value> = (0..5000)
            .map(|i| json!({"id": format!("m{i}"), "name": "n".repeat(500), "version": "1.0.0"}))
            .chain([json!({"id": "m1", "name": "twice", "version": "1.0.0"})])
            .collect();
        let read = saved(Value::Array(many));
        assert_eq!(read.len(), super::super::limits::WORLD_MODS);
        assert!(read.iter().all(|m| m.name.len() == super::super::limits::NAME_CHARS));
        let odd = saved(json!([
            {"id": "aa", "version": "1.0.0"},
            {"id": "bb", "name": "x\n\u{1b}y", "version": "1.0.0", "missing": 1, "ask": "no"},
            {"id": "bb", "name": "second", "version": "3.0.0"},
        ]));
        assert_eq!(odd.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["aa", "xy"]);
        assert!(!odd[1].missing && !odd[1].settled);
    }
}
