//! v1.5 Track 3: `/bossbar` (`BossBarCommands`) over the world's
//! [`BossBars`](crate::bossbar::BossBars).

use super::data::resource_id;
use super::reader::{Parse, Reader};
use super::selector::{PLAYERS, Selector};
use super::{Server, Source};
use crate::bossbar::{Color, Style};

#[derive(Clone, Debug)]
pub enum Setting {
    Color(Color),
    Max(i32),
    Name(crate::text::Text),
    Players(Option<Selector>),
    Style(Style),
    Value(i32),
    Visible(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Query {
    Max,
    Players,
    Value,
    Visible,
}

#[derive(Clone, Debug)]
pub enum BossBarCmd {
    Add(String, crate::text::Text),
    Remove(String),
    List,
    Get(String, Query),
    Set(String, Setting),
}

/// `/bossbar`, after its word.
pub fn parse(r: &mut Reader) -> Parse<BossBarCmd> {
    r.space()?;
    let what = r.literal(&["add", "get", "list", "remove", "set"])?;
    if what == "list" {
        return Ok(BossBarCmd::List);
    }
    r.space()?;
    let id = resource_id(r)?;
    match what {
        "add" => {
            r.space()?;
            Ok(BossBarCmd::Add(id, super::display::component(r)?))
        }
        "remove" => Ok(BossBarCmd::Remove(id)),
        "get" => {
            r.space()?;
            let q = match r.literal(&["max", "players", "value", "visible"])? {
                "max" => Query::Max,
                "players" => Query::Players,
                "value" => Query::Value,
                _ => Query::Visible,
            };
            Ok(BossBarCmd::Get(id, q))
        }
        _ => {
            r.space()?;
            let word = r.literal(&["color", "max", "name", "players", "style", "value", "visible"])?;
            if word == "players" {
                let targets = if r.more()? { Some(Selector::parse(r, PLAYERS)?) } else { None };
                return Ok(BossBarCmd::Set(id, Setting::Players(targets)));
            }
            r.space()?;
            let setting = match word {
                "color" => {
                    Setting::Color(Color::from_name(r.literal(&Color::ALL.map(Color::name))?).expect("a colour"))
                }
                "style" => Setting::Style(Style::from_name(r.literal(&Style::ALL.map(Style::name))?).expect("a style")),
                "max" => Setting::Max(r.int(1, i32::MAX)?),
                "value" => Setting::Value(r.int(0, i32::MAX)?),
                "name" => Setting::Name(super::display::component(r)?),
                _ => Setting::Visible(r.bool()?),
            };
            Ok(BossBarCmd::Set(id, setting))
        }
    }
}

impl Server<'_> {
    pub(super) fn bossbar(&mut self, source: &Source, cmd: &BossBarCmd) -> Result<i32, String> {
        let online: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let Some(bars) = self.bossbars.as_deref_mut() else {
            return Err("Boss bars aren't available here".into());
        };
        let unknown = |id: &str| format!("No bossbar exists with the ID '{id}'");
        let (line, result) = match cmd {
            BossBarCmd::Add(id, name) => {
                if !bars.add(id, name) {
                    return Err(format!("A bossbar already exists with the ID '{id}'"));
                }
                (format!("Created custom bossbar [{name}]"), bars.len() as i32)
            }
            BossBarCmd::Remove(id) => {
                let name = bars.get(id).ok_or_else(|| unknown(id))?.display_name();
                bars.remove(id);
                (format!("Removed custom bossbar {name}"), bars.len() as i32)
            }
            BossBarCmd::List => {
                let all = bars.in_java_order();
                if all.is_empty() {
                    ("There are no custom bossbars active".into(), 0)
                } else {
                    let names: Vec<String> = all.iter().map(|b| b.display_name()).collect();
                    (
                        format!("There are {} custom bossbar(s) active: {}", all.len(), names.join(", ")),
                        all.len() as i32,
                    )
                }
            }
            BossBarCmd::Get(id, q) => {
                let bar = bars.get(id).ok_or_else(|| unknown(id))?;
                let name = bar.display_name();
                match q {
                    Query::Value => (format!("Custom bossbar {name} has a value of {}", bar.value), bar.value),
                    Query::Max => (format!("Custom bossbar {name} has a maximum of {}", bar.max), bar.max),
                    Query::Visible if bar.visible => (format!("Custom bossbar {name} is currently visible"), 1),
                    Query::Visible => (format!("Custom bossbar {name} is currently hidden"), 0),
                    Query::Players => {
                        let here: Vec<&str> = bar
                            .players
                            .iter()
                            .map(|(p, _)| p.as_str())
                            .filter(|p| online.iter().any(|o| o == p))
                            .collect();
                        if here.is_empty() {
                            (format!("Custom bossbar {name} has no players currently online"), 0)
                        } else {
                            let line = format!(
                                "Custom bossbar {name} has {} player(s) currently online: {}",
                                here.len(),
                                here.join(", ")
                            );
                            (line, here.len() as i32)
                        }
                    }
                }
            }
            BossBarCmd::Set(id, Setting::Players(targets)) => {
                bars.get(id).ok_or_else(|| unknown(id))?;
                return self.set_bar_players(source, id, targets.as_ref());
            }
            BossBarCmd::Set(id, setting) => {
                let bar = bars.get(id).ok_or_else(|| unknown(id))?;
                let name = bar.display_name();
                let same = match setting {
                    Setting::Color(c) => bar.color == *c,
                    Setting::Style(s) => bar.style == *s,
                    Setting::Max(n) => bar.max == *n,
                    Setting::Value(n) => bar.value == *n,
                    Setting::Name(n) => bar.name == *n,
                    Setting::Visible(v) => bar.visible == *v,
                    Setting::Players(_) => false,
                };
                if same {
                    return Err(match setting {
                        Setting::Color(_) => "Nothing changed. That's already the color of this bossbar",
                        Setting::Style(_) => "Nothing changed. That's already the style of this bossbar",
                        Setting::Max(_) => "Nothing changed. That's already the maximum of this bossbar",
                        Setting::Value(_) => "Nothing changed. That's already the value of this bossbar",
                        Setting::Name(_) => "Nothing changed. That's already the name of this bossbar",
                        Setting::Visible(true) => "Nothing changed. The bossbar is already visible",
                        _ => "Nothing changed. The bossbar is already hidden",
                    }
                    .into());
                }
                if let Setting::Visible(v) = setting {
                    bars.set_visible(id, *v);
                }
                let bar = bars.get_mut(id).expect("a bar");
                match setting {
                    Setting::Color(c) => {
                        bar.color = *c;
                        (format!("Custom bossbar {name} has changed color"), 0)
                    }
                    Setting::Style(s) => {
                        bar.style = *s;
                        (format!("Custom bossbar {name} has changed style"), 0)
                    }
                    Setting::Max(n) => {
                        bar.set_max(*n);
                        (format!("Custom bossbar {name} has changed maximum to {n}"), *n)
                    }
                    Setting::Value(n) => {
                        bar.set_value(*n);
                        (format!("Custom bossbar {name} has changed value to {n}"), *n)
                    }
                    Setting::Name(n) => {
                        bar.name = n.clone();
                        (format!("Custom bossbar {} has been renamed", bar.display_name()), 0)
                    }
                    Setting::Visible(true) => (format!("Custom bossbar {name} is now visible"), 0),
                    _ => (format!("Custom bossbar {name} is now hidden"), 0),
                }
            }
        };
        // v1.12 Track 6: `/bossbar list`'s answer is the caller's alone.
        if matches!(cmd, BossBarCmd::List) {
            self.answer(line)
        } else {
            self.say(line)
        }
        Ok(result)
    }

    /// `CustomBossEvent.setPlayers`, by name.
    fn set_bar_players(&mut self, source: &Source, id: &str, targets: Option<&Selector>) -> Result<i32, String> {
        let wanted: Vec<String> = match targets {
            Some(s) => {
                let found = self.optional(s, source)?;
                found.into_iter().filter(|t| matches!(t, super::Target::Player(_))).map(|t| self.name(t)).collect()
            }
            None => Vec::new(),
        };
        let online: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let bars = self.bossbars.as_deref_mut().expect("boss bars");
        let had: Vec<String> =
            bars.get(id).map(|b| b.players.iter().map(|(p, _)| p.clone()).collect()).unwrap_or_default();
        let gone: Vec<&String> = had.iter().filter(|p| !wanted.contains(p)).collect();
        let new: Vec<&String> = wanted.iter().filter(|p| !had.contains(p)).collect();
        if gone.is_empty() && new.is_empty() {
            return Err("Nothing changed. Those players are already on the bossbar with nobody to add or remove".into());
        }
        for p in gone {
            bars.remove_player(id, p);
        }
        for p in new {
            bars.add_player(id, p);
        }
        let bar = bars.get(id).expect("a bar");
        let name = bar.display_name();
        let here = bar.players.iter().filter(|(p, _)| online.contains(p)).count();
        if here == 0 {
            self.say(format!("Custom bossbar {name} no longer has any players"));
        } else {
            self.say(format!("Custom bossbar {name} now has {} player(s): {}", wanted.len(), wanted.join(", ")));
        }
        Ok(here as i32)
    }
}
