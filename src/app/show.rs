//! v1.14 Track 7: `--show`, for captures of what a player only sees while
//! they or someone else is doing something: an item in use, a totem
//! spinning, the Tab list held open, the world saving, lying in bed. Nothing
//! else sets any of it.

use voxelcraft::agent::Agent;
use voxelcraft::content::item_use::{UseAnimation, Using};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::session::PlayerSession;

use super::{Game, keys};

#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// `player,NAME,X,Y,Z,YAW[,ITEM[,off]]`: another player stands there,
    /// holding the item.
    Player { name: String, feet: [f64; 3], yaw: f32, item: Option<Item>, off: bool },
    /// `use,TICKS[,off][,PLAYER]`: the host, or another player, has used the
    /// selected or off-hand item for this long.
    Use { ticks: u32, off: bool, player: Option<String> },
    /// `totem,TICKS`: a totem's turn over the view, this far in, with its
    /// burst every dozen frames.
    Totem(u32),
    /// `players[,NAME=MS...]`: the Tab list, with these latencies.
    Players(Vec<(String, u32)>),
    /// `hotbar,TEXT`: the selected stack has just arrived, with its name
    /// over the hotbar and this action bar message over that.
    Hotbar(String),
    /// `saving`: "Saving world" in the corner.
    Saving,
    /// `asleep`: lying down, a second in.
    Asleep,
    /// `sneak,PLAYER`: another player sneaks.
    Sneak(String),
    /// `distortion,PERCENT`: the Distortion Effects option.
    Distortion(f32),
}

impl Show {
    pub fn parse(v: &str) -> Result<Self, String> {
        let bad = || {
            format!(
                "--show: expected player,name,x,y,z,yaw[,item[,off]], use,ticks[,off][,player], totem,ticks, players[,name=ms...], hotbar,text, saving, asleep, sneak,player or distortion,percent (got {v})"
            )
        };
        let mut parts = v.split(',').map(str::trim);
        let kind = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        let ticks = || rest.first().and_then(|t| t.parse().ok()).ok_or_else(bad);
        Ok(match kind {
            "player" => {
                let [name, place @ ..] = &rest[..] else { return Err(bad()) };
                let [x, y, z, yaw] = place
                    .get(..4)
                    .and_then(|p| p.iter().map(|v| v.parse::<f64>().ok()).collect::<Option<Vec<_>>>())
                    .and_then(|p| <[f64; 4]>::try_from(p).ok())
                    .filter(|_| voxelcraft::control::valid_name(name))
                    .ok_or_else(bad)?;
                let item = place.get(4).map(|i| Item::from_name(i).ok_or_else(|| format!("--show: unknown item {i}")));
                Self::Player {
                    name: name.to_string(),
                    feet: [x, y, z],
                    yaw: yaw as f32,
                    item: item.transpose()?,
                    off: place.get(5) == Some(&"off"),
                }
            }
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
            "hotbar" if !rest.is_empty() => Self::Hotbar(rest.join(",")),
            "saving" => Self::Saving,
            "asleep" => Self::Asleep,
            "distortion" => Self::Distortion(ticks()?.min(100) as f32 / 100.0),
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
        let began = self.shows.1 == 0;
        self.shows.1 = self.shows.1.saturating_add(1);
        for show in self.shows.0.clone() {
            match show {
                Show::Player { name, feet, yaw, item, off } => {
                    if !began {
                        continue;
                    }
                    let mut agent = Agent::new(feet.into());
                    agent.session.player.yaw = yaw.to_radians();
                    let stack = item.map(|i| Stack::new(i, 1));
                    if off {
                        agent.session.inventory.offhand = stack;
                    } else {
                        agent.session.inventory.slots[agent.selected] = stack;
                    }
                    self.agents.insert(name.clone(), agent);
                    if let Some(bot) = self.agents.players.get_mut(&name) {
                        bot.active = true;
                    }
                }
                Show::Use { ticks, off, player: None } => {
                    hold_use(&mut self.session, self.body.actions.selected, off, ticks);
                }
                Show::Use { ticks, off, player: Some(name) } => {
                    if let Some(bot) = self.agents.players.get_mut(&name) {
                        hold_use(&mut bot.agent.session, bot.agent.selected, off, ticks);
                    }
                }
                Show::Totem(ticks) => {
                    // Again and again, since a capture waits for the scene
                    // to load; not at once, since the world has to have
                    // seen the player before.
                    if self.shows.1 % 12 == 4 {
                        self.session.vitals.totems_used += 1;
                    }
                    let stack = Stack::new(Item::TOTEM_OF_UNDYING, 1);
                    self.view.activation = Some(super::view::Activation { stack, ticks, off: [0.4, -0.2] });
                }
                Show::Players(latencies) => {
                    self.keys.insert(self.settings.keys.get(keys::Action::PlayerList));
                    self.across.latency.receive(latencies);
                }
                Show::Hotbar(text) => {
                    self.view.name.hold();
                    self.view.bar.show(text.into());
                    self.view.pops.hold(self.body.actions.selected);
                }
                Show::Saving => self.saving.hold(),
                Show::Distortion(scale) => self.settings.distortion = scale,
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
        assert_eq!(Show::parse("distortion,50"), Ok(Show::Distortion(0.5)));
        assert_eq!(Show::parse("hotbar,Checkpoint, 2"), Ok(Show::Hotbar("Checkpoint,2".into())));
        assert_eq!(Show::parse("sneak,Alex"), Ok(Show::Sneak("Alex".into())));
        let sam = Show::Player { name: "Sam".into(), feet: [1.0, 2.5, -3.0], yaw: 90.0, item: None, off: false };
        assert_eq!(Show::parse("player,Sam,1,2.5,-3,90"), Ok(sam));
        let shield = Show::parse("player,Sam,1,2.5,-3,90,shield,off");
        assert!(matches!(shield, Ok(Show::Player { item: Some(Item::SHIELD), off: true, .. })), "{shield:?}");
        for bad in [
            "player,Sam",
            "player,Sam,1,2,3",
            "player,Sam,1,2,3,4,nothing",
            "use",
            "use,x",
            "totem",
            "sneak",
            "hotbar",
            "players,Alex",
            "jump",
            "",
        ] {
            assert!(Show::parse(bad).is_err(), "{bad}");
        }
    }
}
