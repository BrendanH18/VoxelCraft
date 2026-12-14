//! v1.8 Track 7: `/waypoint` (`WaypointCommand`): the level's waypoints,
//! and the colour and style of one waypoint's locator bar icon.
//!
//! A waypoint is a living entity whose `waypoint_transmit_range` is above
//! zero ([`crate::waypoints`]). The icon is kept on the player's session or
//! the mob and saved with it; the running game's waypoint manager sees the
//! new icon on its next tick and sends it again, as `mutateIcon`'s untrack
//! and track do.

use super::reader::{Parse, Reader};
use super::selector::{ENTITY, Selector};
use super::{Server, Source, Target};
use crate::entity::targets::Key;
use crate::scoreboard::TeamColor;
use crate::waypoints::{self, DEFAULT_STYLE, Icon};

#[derive(Clone, Debug, PartialEq)]
pub enum WaypointCmd {
    List,
    Modify(Box<Selector>, Change),
}

/// What `modify` changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// `color <team colour>`.
    Color(TeamColor),
    /// `color hex <RGB|RRGGBB>`.
    Hex(u32),
    ColorReset,
    /// `style set <id>`; `style reset` sets `minecraft:default`.
    Style(String),
}

/// `HexColorArgument.parse`: three digits (each doubled) or six.
pub fn parse_hex(text: &str) -> Option<u32> {
    if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match text.len() {
        3 => {
            let d = |i: usize| u32::from_str_radix(&text[i..=i], 16).expect("a hex digit") * 17;
            Some(d(0) << 16 | d(1) << 8 | d(2))
        }
        6 => u32::from_str_radix(text, 16).ok(),
        _ => None,
    }
}

/// `/waypoint …`, after its word.
pub(super) fn parse(r: &mut Reader) -> Parse<WaypointCmd> {
    r.space()?;
    if r.literal(&["list", "modify"])? == "list" {
        return Ok(WaypointCmd::List);
    }
    r.space()?;
    let target = Selector::parse(r, ENTITY)?;
    r.space()?;
    let change = match r.literal(&["color", "style"])? {
        "color" => {
            r.space()?;
            let at = r.at;
            let mut words = vec!["hex", "reset"];
            words.extend(TeamColor::ALL.iter().map(|c| c.name()));
            r.suggest(at, words);
            let word = r.token();
            match word {
                "reset" => Change::ColorReset,
                "hex" => {
                    r.space()?;
                    let at = r.at;
                    let text = r.token();
                    match parse_hex(text) {
                        Some(rgb) => Change::Hex(rgb),
                        None => return r.error_at(at, format!("Invalid hex color code '{text}'")),
                    }
                }
                name => match TeamColor::from_name(name) {
                    Some(c) => Change::Color(c),
                    None if name.is_empty() => return r.incomplete(),
                    None => return r.error_at(at, format!("Unknown color '{name}'")),
                },
            }
        }
        _ => {
            r.space()?;
            match r.literal(&["reset", "set"])? {
                "reset" => Change::Style(DEFAULT_STYLE.into()),
                _ => {
                    r.space()?;
                    r.suggest(r.at, ["default", "bowtie"]);
                    let at = r.at;
                    let id = r.id()?;
                    if !crate::resource_pack::stack::valid_location(
                        id.split_once(':').map_or("minecraft", |(ns, _)| ns),
                        id.split_once(':').map_or(id, |(_, p)| p),
                    ) {
                        return r.error_at(at, "Invalid ID");
                    }
                    Change::Style(waypoints::with_namespace(id))
                }
            }
        }
    };
    Ok(WaypointCmd::Modify(Box::new(target), change))
}

impl Server<'_> {
    /// `ServerWaypointManager.transmitters()` of the source's level: the
    /// players (who are all in the host's level) and mobs whose transmit
    /// range is above zero.
    pub(super) fn waypoint_transmitters(&self, source: &Source) -> Vec<Target> {
        let mut out = Vec::new();
        if source.dimension == self.dimension {
            for (i, p) in self.players.iter().enumerate() {
                if waypoints::player_transmit_range(p.session) > 0.0 {
                    out.push(Target::Player(i));
                }
            }
        }
        if let Some(l) = self.level_of(source.dimension) {
            for (i, m) in self.levels[l].entities.mobs.iter().enumerate() {
                if waypoints::mob_transmit_range(m) > 0.0 {
                    out.push(Target::Entity(l, Key::Mob(i)));
                }
            }
        }
        out
    }

    /// `WaypointArgument.getWaypoint`'s test: a living entity.
    fn icon_mut(&mut self, t: Target) -> Option<&mut Icon> {
        match t {
            Target::Player(i) => Some(&mut self.players[i].session.waypoint_icon),
            Target::Entity(l, Key::Mob(i)) => {
                Some(self.levels[l].entities.mobs[i].waypoint_icon.get_or_insert_with(Default::default))
            }
            _ => None,
        }
    }

    pub(super) fn waypoint(&mut self, source: &Source, cmd: &WaypointCmd) -> Result<i32, String> {
        let dimension = super::parse::dimension_id(source.dimension);
        let (target, change) = match cmd {
            WaypointCmd::List => {
                let found = self.waypoint_transmitters(source);
                if found.is_empty() {
                    self.answer(format!("No waypoints in {dimension}"));
                    return Ok(0);
                }
                let names: Vec<String> = found.iter().map(|&t| self.display_name(t)).collect();
                self.answer(format!("{} waypoint(s) in {dimension}: {}", found.len(), names.join(", ")));
                return Ok(found.len() as i32);
            }
            WaypointCmd::Modify(target, change) => (self.target(target, source)?, change),
        };
        let Some(icon) = self.icon_mut(target) else {
            return Err("Selected entity is not a waypoint".into());
        };
        let line = match change {
            Change::Color(c) => {
                icon.color = Some(c.rgb());
                format!("Waypoint color is now {}", c.name())
            }
            Change::Hex(rgb) => {
                icon.color = Some(*rgb);
                format!("Waypoint color is now {rgb:06X}")
            }
            Change::ColorReset => {
                icon.color = None;
                "Reset waypoint color".to_string()
            }
            Change::Style(id) => {
                icon.style = id.clone();
                "Waypoint style changed".to_string()
            }
        };
        // A mob's icon is kept only while it has data.
        if let Target::Entity(l, Key::Mob(i)) = target {
            let m = &mut self.levels[l].entities.mobs[i];
            if m.waypoint_icon.as_deref().is_some_and(|i| !i.has_data()) {
                m.waypoint_icon = None;
            }
        }
        self.answer(line);
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours_are_javas() {
        assert_eq!(parse_hex("F0A"), Some(0xFF00AA));
        assert_eq!(parse_hex("12ab9F"), Some(0x12AB9F));
        assert_eq!(parse_hex("12345"), None);
        assert_eq!(parse_hex("GGG"), None);
        assert_eq!(parse_hex(""), None);
    }
}
