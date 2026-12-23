//! `Entity.teleportSpectators` of Java 26.4.1: a player who goes to another
//! level takes along who sees through them, and the view through them ends.
//! Here they follow once that player has arrived, to where they came out.
//! Split-screen and agent players share the host's level, so for them the
//! view only ends.

use glam::DVec3;

use super::super::guest_travel::{Place, TripRoute};
use super::super::{Game, GameMode, dimension::Arrival};
use crate::world::terrain::Dimension;
use voxelcraft::entity::PlayerId;
use voxelcraft::session::PlayerSession;

/// The player a view was through, once they aren't in its level.
enum Found {
    /// Dead, out of the game or watching the End credits.
    Gone,
    Travelling,
    In(Dimension, DVec3),
}

/// Whether `session` still has nothing else to look at.
fn waits(session: &PlayerSession) -> bool {
    session.mode == GameMode::Spectator && session.camera.is_none() && !session.vitals.is_dead()
}

impl Game {
    /// Where player `id` is, with no background level swapped in.
    fn find_player(&self, id: PlayerId) -> Found {
        if id == PlayerId::HOST {
            return match self.arrival {
                _ if !self.has_host() || self.credits.is_some() || self.session.vitals.is_dead() => Found::Gone,
                Some(_) => Found::Travelling,
                None => Found::In(self.dimension, self.session.player.pos),
            };
        }
        if let Some(trip) = self.player_trips.iter().find(|t| t.bot.id == id) {
            let gone = trip.credits || trip.bot.agent.session.vitals.is_dead();
            return if gone { Found::Gone } else { Found::Travelling };
        }
        let levels = self.levels.iter().map(|l| (l.dimension, &l.players));
        std::iter::once((self.dimension, &self.agents.players))
            .chain(levels)
            .flat_map(|(d, players)| players.values().map(move |b| (d, b)))
            .find(|(_, b)| b.id == id && b.active && !b.agent.session.vitals.is_dead())
            .map_or(Found::Gone, |(d, b)| Found::In(d, b.agent.session.player.pos))
    }

    /// Once a tick, after the levels and the trips between them: whoever
    /// lost the player they saw through ([`PlayerSession::camera_left`])
    /// goes after them.
    pub(in crate::app) fn take_spectators_along(&mut self) {
        if !self.runs_levels() {
            return;
        }
        if let Some(id) = self.session.camera_left {
            let ready = self.arrival.is_none() && self.credits.is_none();
            match self.find_player(id) {
                _ if !waits(&self.session) => self.session.camera_left = None,
                Found::Travelling => {}
                Found::In(..) if !ready => {}
                Found::In(to, pos) if to != self.dimension => {
                    self.session.camera_left = None;
                    self.depart(to, Arrival::Command { pos });
                }
                _ => self.session.camera_left = None,
            }
        }
        let levels = self.levels.iter().map(|l| (l.dimension, &l.players));
        let left: Vec<(String, PlayerId, Dimension)> = std::iter::once((self.dimension, &self.agents.players))
            .chain(levels)
            .flat_map(|(d, players)| players.iter().map(move |(name, bot)| (d, name, bot)))
            .filter_map(|(d, name, bot)| Some((name.clone(), bot.agent.session.camera_left?, d)))
            .collect();
        for (name, id, here) in left {
            let found = self.find_player(id);
            let after = |g: &mut Self| {
                let keeps = g.keeps_levels();
                let Some(bot) = g.agents.players.get_mut(&name) else { return };
                let follows = bot.active && bot.lan_guest && keeps && waits(&bot.agent.session);
                match found {
                    Found::Travelling if follows => return,
                    Found::In(to, pos) if follows && to != here => {
                        return g.depart_player(&name, to, TripRoute::At { pos });
                    }
                    _ => {}
                }
                bot.agent.session.camera_left = None;
            };
            match self.place_of(&name) {
                Some(Place::Here) => after(self),
                Some(Place::Level(i)) => self.with_level(i, after),
                _ => {}
            }
        }
    }
}
