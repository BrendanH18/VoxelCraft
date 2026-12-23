//! v1.14: `Entity.teleportSpectators`: whoever sees through a player's eyes
//! goes along when it changes level, and lets go of it there. Java sends
//! them in the same moment; here the one they watch may still be waiting
//! for its ground, so they wait where it left them until it has arrived.

use voxelcraft::commands::riding::Camera;
use voxelcraft::entity::PlayerId;
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;

use crate::app::Game;
use crate::app::across_levels::Spot;
use crate::world::terrain::Dimension;

/// The player whose eyes `session` sees through.
pub(in crate::app) fn watched_player(session: &PlayerSession) -> Option<PlayerId> {
    match session.camera? {
        Camera::Player(id) if session.mode == GameMode::Spectator => Some(id),
        _ => None,
    }
}

/// `session`'s view stays where it is for this tick.
pub(in crate::app) fn hold_camera(session: &mut PlayerSession) {
    let player = &mut session.player;
    player.vel = glam::DVec3::ZERO;
    player.spectated_from = Some([player.yaw, player.pitch]);
}

impl Game {
    /// `Entity.isAlive` of the host as others see it: in play, neither dead
    /// nor away in the End credits (`showEndCredits` removes the player).
    pub(in crate::app) fn host_watchable(&self) -> bool {
        self.has_host() && self.credits.is_none() && !self.session.vitals.is_dead()
    }

    /// Whether a player who isn't in the level swapped in still plays, in
    /// another level or on the way to one, so that those who see through
    /// its eyes wait to follow it.
    pub(in crate::app) fn plays_elsewhere(&self, id: PlayerId) -> bool {
        if id == PlayerId::HOST {
            return !self.host_here() && self.host_watchable();
        }
        let away = match self.spot_of(id) {
            None | Some((Spot::Here, _)) => false,
            Some((Spot::Trip(i), _)) => !self.player_trips[i].credits,
            Some(_) => true,
        };
        away && self.bot_anywhere(id).is_some_and(|b| b.active && !b.agent.session.vitals.is_dead())
    }

    /// The level player `id` is in, once it has arrived there (between the
    /// levels' ticks).
    fn arrived_in(&self, id: PlayerId) -> Option<Dimension> {
        if id == PlayerId::HOST {
            return (self.has_host() && self.credits.is_none() && self.arrival.is_none()).then_some(self.dimension);
        }
        match self.spot_of(id)? {
            (Spot::Here, name) => {
                let bot = self.agents.players.get(name)?;
                (bot.active && !(bot.follows_host && self.arrival.is_some())).then_some(self.dimension)
            }
            (Spot::Level(i), name) => self.levels[i].players.get(name)?.active.then(|| self.levels[i].dimension),
            _ => None,
        }
    }

    fn session_of(&self, id: PlayerId) -> Option<&PlayerSession> {
        if id == PlayerId::HOST { Some(&self.session) } else { self.bot_anywhere(id).map(|b| &b.agent.session) }
    }

    /// After the levels have ticked and the travellers have arrived: the
    /// spectators of those who came out in another level follow them.
    /// Split-screen and agent players go nowhere without the host, so they
    /// only let go.
    pub(in crate::app) fn take_spectators_along(&mut self) {
        if !self.runs_levels() {
            return;
        }
        let host = self.has_host().then_some((PlayerId::HOST, &self.session));
        let bots = self.online_bots().map(|(_, b)| (b.id, &b.agent.session));
        let left: Vec<(PlayerId, PlayerId, Dimension)> = (host.into_iter().chain(bots))
            .filter_map(|(id, session)| {
                let watched = watched_player(session)?;
                let to = self.arrived_in(watched).filter(|&d| self.arrived_in(id).is_some_and(|here| here != d))?;
                Some((id, watched, to))
            })
            .collect();
        let mut travels = Vec::new();
        for (id, watched, to) in left {
            let Some(player) = self.session_of(watched).map(|s| &s.player) else { continue };
            let (pos, yaw, pitch) = (player.pos, player.yaw, player.pitch);
            let alone = id == PlayerId::HOST || self.bot_anywhere(id).is_some_and(|b| b.lan_guest);
            let session = match id {
                PlayerId::HOST => &mut self.session,
                _ => match self.bot_anywhere_mut(id) {
                    Some(bot) => &mut bot.agent.session,
                    None => continue,
                },
            };
            session.camera = None;
            session.player.spectated_eye = None;
            session.player.spectated_from = None;
            if alone {
                (session.player.yaw, session.player.pitch) = (yaw, pitch);
                travels.push((id, to, pos));
            }
        }
        if !travels.is_empty() {
            self.command_travel(travels);
        }
    }
}
