//! v1.14 Track 7: `--show`, for captures of what a player only sees while
//! they or someone else is doing something: an item in use, a totem
//! spinning, the Tab list held open, the world saving, lying in bed. Nothing
//! else sets any of it.

use voxelcraft::content::item_use::{UseAnimation, Using};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::session::PlayerSession;

use super::{Game, keys};

#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// `use,TICKS[,off][,PLAYER]`: the host, or a follower, has used the
    /// selected or off-hand item for this long.
    Use { ticks: u32, off: bool, player: Option<String> },
    /// `totem,TICKS`: a totem's turn over the view, this far in, with its
    /// burst from when the scene was ready.
    Totem(u32),
    /// `players[,NAME=MS...]`: the Tab list, with these latencies.
    Players(Vec<(String, u32)>),
    /// `saving`: "Saving world" in the corner.
    Saving,
    /// `asleep`: lying down, a second in.
    Asleep,
    /// `sneak,PLAYER`: a follower sneaks.
    Sneak(String),
}

impl Show {
    pub fn parse(v: &str) -> Result<Self, String> {
        let bad = || {
            format!(
                "--show: expected use,ticks[,off][,player], totem,ticks, players[,name=ms...], saving, asleep or sneak,player (got {v})"
            )
        };
        let mut parts = v.split(',').map(str::trim);
        let kind = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        let ticks = || rest.first().and_then(|t| t.parse().ok()).ok_or_else(bad);
        Ok(match kind {
            "use" => Self::Use {
                ticks: ticks()?,
                off: rest[1..].contains(&"off"),
                player: rest[1..].iter().find(|p| **p != "off").map(|p| p.to_string()),
            },
            "totem" => Self::Totem(ticks()?),
            "players" => Self::Players(
                rest.iter()
                    .map(|p| {
                        let (name, ms) = p.split_once('=').ok_or_else(bad)?;
                        Ok((name.to_string(), ms.parse().map_err(|_| bad())?))
                    })
                    .collect::<Result<_, String>>()?,
            ),
            "saving" => Self::Saving,
            "asleep" => Self::Asleep,
            "sneak" => Self::Sneak(rest.first().ok_or_else(bad)?.to_string()),
            _ => return Err(bad()),
        })
    }
}

fn hold_use(session: &mut PlayerSession, selected: usize, off: bool, ticks: u32) {
    let stack = if off { session.inventory.offhand } else { session.inventory.get(selected) };
    let using = stack.and_then(|s| {
        let duration = match UseAnimation::of(s.item) {
            UseAnimation::Eat | UseAnimation::Drink => 32,
            UseAnimation::Crossbow => 28,
            UseAnimation::Brush => 200,
            UseAnimation::TootHorn => 140,
            UseAnimation::Spyglass => 1200,
            _ => voxelcraft::content::item_use::LONGEST,
        };
        Using::new(&s, off, ticks, duration)
    });
    session.show_using(using);
}

impl Game {
    /// Once a frame before the hands move, once the scene stands. `began`
    /// is that first frame.
    pub(super) fn show_scripted(&mut self) {
        if self.shows.0.is_empty() || !self.placed {
            return;
        }
        let began = !std::mem::replace(&mut self.shows.1, true);
        for show in self.shows.0.clone() {
            match show {
                Show::Use { ticks, off, player: None } => {
                    hold_use(&mut self.session, self.body.actions.selected, off, ticks);
                }
                Show::Use { ticks, off, player: Some(name) } => {
                    if let Some(bot) = self.agents.players.get_mut(&name) {
                        hold_use(&mut bot.agent.session, bot.agent.selected, off, ticks);
                    }
                }
                Show::Totem(ticks) => {
                    if began {
                        self.session.vitals.totems_used += 1;
                    }
                    let stack = Stack::new(Item::TOTEM_OF_UNDYING, 1);
                    self.view.activation = Some(super::view::Activation { stack, ticks, off: [0.4, -0.2] });
                }
                Show::Players(latencies) => {
                    self.keys.insert(self.settings.keys.get(keys::Action::PlayerList));
                    self.across.latency.receive(latencies);
                }
                Show::Saving => self.saving.begin(),
                Show::Asleep => {
                    if began {
                        self.session.begin_sleep(None, self.session.player.pos);
                    }
                    self.session.sleeping = Some(1.0);
                }
                Show::Sneak(name) => {
                    if let Some(bot) = self.agents.players.get_mut(&name) {
                        bot.agent.session.player.sneaking = true;
                        bot.agent.session.player.pose = voxelcraft::entity::model::PlayerPose::Crouching;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_are_parsed_or_refused() {
        assert_eq!(Show::parse("use,12"), Ok(Show::Use { ticks: 12, off: false, player: None }));
        let other = Show::Use { ticks: 3, off: true, player: Some("Alex".into()) };
        assert_eq!(Show::parse("use,3,off,Alex"), Ok(other));
        assert_eq!(Show::parse("totem,10"), Ok(Show::Totem(10)));
        assert_eq!(Show::parse("players,Alex=300"), Ok(Show::Players(vec![("Alex".into(), 300)])));
        assert_eq!(Show::parse("players"), Ok(Show::Players(vec![])));
        assert_eq!(Show::parse("sneak,Alex"), Ok(Show::Sneak("Alex".into())));
        for bad in ["use", "use,x", "totem", "sneak", "players,Alex", "jump", ""] {
            assert!(Show::parse(bad).is_err(), "{bad}");
        }
    }
}
