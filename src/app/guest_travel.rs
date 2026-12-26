//! v1.10 Track 1: LAN guests travel between dimensions alone, as Java's
//! `ServerPlayer`s do ([verification record](../../docs/verification/2026-12-10-v1.10-track-1-per-player-dimensions.md)).
//!
//! A guest lives in the level it plays in: the host's (`self.agents.players`)
//! or a background level's own players ([`super::levels::Level::players`]),
//! which [`Game::with_level`] swaps in as it ticks that level, so the guest's
//! input, moves, portals, mobs, chunks and snapshot all come from its own
//! level. Through a Nether portal, an End portal or gateway, a respawn, a
//! pearl or `/tp` and `/execute in`, a guest leaves its level on a
//! [`PlayerTrip`] (`ServerPlayer.teleport` and `PlayerList.respawn`, which
//! take the player out of one `ServerLevel` and add them to another) and
//! arrives once its destination's ground has loaded. The host's own trips
//! leave the other players where they are. Since v1.15 this includes
//! controller seats and CLI agents, with the same profiles and trips.

use glam::{DVec3, IVec3};
use serde_json::json;

use crate::world::block::Block;
use crate::world::portal::PortalKind;
use crate::world::terrain::Dimension;
use voxelcraft::commands::riding::Camera;
use voxelcraft::entity::PlayerId;

use super::Game;
use super::agents::Bot;
use super::portal_travel::Route;

mod vehicles;

enum GatewayExit {
    Gone,
    Waiting,
    Ready(DVec3),
}

/// Where a travelling player comes out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TripRoute {
    /// Through a Nether portal or into the End, as an entity's trip.
    Portal(Route),
    /// Dead, to the respawn point in the level the trip leads to, where it
    /// respawns from its death screen (`PlayerList.respawn`).
    Respawn,
    /// Out of the End through its exit portal: to its bed, its charged
    /// anchor or the world spawn, alive (`EndPortalBlock
    /// .getPortalDestination` for a player,
    /// `findRespawnPositionAndUseSpawnBlock`).
    Home,
    /// A living player's blocked home is still on their profile. Continue
    /// to the shared spawn without trying that home again on this trip.
    SharedSpawn,
    /// Where a command sent them.
    At { pos: DVec3 },
    /// Where their pearl landed: the teleport's sound and 5 damage on
    /// arrival (`ThrownEnderpearl.onHit`).
    Pearl { pos: DVec3 },
}

impl Game {
    /// As on the keyboard, an explicit Overworld destination wins over
    /// a personal or shared spawn set in another dimension.
    pub(super) fn dimension_command_trip(&self, name: &str, to: Dimension) -> TripRoute {
        match to {
            Dimension::Nether => {
                TripRoute::Portal(Route::Nether(crate::world::portal::PortalTrip::without_portal(IVec3::new(0, 64, 0))))
            }
            Dimension::End => TripRoute::Portal(Route::EndSpawn { vel: DVec3::ZERO }),
            Dimension::Overworld if self.home_level(name) == to => TripRoute::Home,
            Dimension::Overworld if self.world_spawn_dimension == to => TripRoute::SharedSpawn,
            Dimension::Overworld => {
                let cell = self.world.generator.sibling(to).find_spawn();
                TripRoute::At { pos: cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) }
            }
            Dimension::Custom(_) => TripRoute::At { pos: self.agents.players[name].agent.session.player.pos },
        }
    }
}

/// A player between levels: out of the one it left, not yet in the next.
pub(super) struct PlayerTrip {
    pub name: String,
    pub bot: Bot,
    pub to: Dimension,
    pub route: TripRoute,
    /// Stop client prediction on every departure, even End to End.
    pub needs_welcome: bool,
    /// The source still owns a parked vehicle until everyone can arrive.
    ride: Option<vehicles::Ride>,
    /// Watching the End credits (`showEndCredits`): the trip waits until the
    /// guest's client or controller view has finished them.
    pub credits: Option<super::credits::GuestCredits>,
}

impl PlayerTrip {
    /// The profile saves the destination even before arrival.
    fn retarget(&mut self, to: Dimension, cell: IVec3) {
        self.to = to;
        self.bot.dimension = Some(to);
        let at = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        self.bot.agent.session.player.pos = at;
        self.bot.agent.previous_pos = at;
    }
}

/// Where a player is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// In the level swapped in (the host's, outside [`Game::with_level`]).
    Here,
    /// In background level `i`.
    Level(usize),
    /// On trip `i`.
    Trip(usize),
}

/// A missing level has no personal ground to inspect. Load the world
/// spawn instead, in the level chosen by `respawn_dimension`.
fn home_ground(bot: &Bot, dimension: Dimension, spawn: IVec3) -> (IVec3, i32) {
    bot.agent.session.respawn_ground(dimension).unwrap_or((spawn, 0))
}

/// The first cell of `block` (any Nether portal state for Nether portals)
/// the box from `min` to `max` overlaps between `bottom` and `top` of the
/// way up its cell.
fn touching(
    world: &crate::world::World,
    (min, max): (DVec3, DVec3),
    block: Block,
    (bottom, top): (f64, f64),
) -> Option<IVec3> {
    let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-6)).floor().as_ivec3());
    let same = |b: Block| b == block || (block == Block::NETHER_PORTAL && b.is_nether_portal());
    (lo.y..=hi.y)
        .filter(|&y| min.y < f64::from(y) + top && max.y > f64::from(y) + bottom)
        .flat_map(|y| (lo.z..=hi.z).flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec3::new(x, y, z))))
        .find(|&p| world.get_block(p).is_some_and(same))
}

impl Game {
    /// Whether the levels players leave stay loaded, so other players can
    /// play in them: not on a LAN client, nor when the world has nowhere
    /// to save them (as [`Game::switch_dimension`] keeps the level left).
    pub(super) fn keeps_levels(&self) -> bool {
        self.lan.client.is_none() && (self.world.writes_records() || self.settings_path.is_none())
    }

    /// Where player `name` is.
    pub(super) fn place_of(&self, name: &str) -> Option<Place> {
        if self.agents.players.contains_key(name) {
            return Some(Place::Here);
        }
        if let Some(i) = self.levels.iter().position(|l| l.players.contains_key(name)) {
            return Some(Place::Level(i));
        }
        self.player_trips.iter().position(|t| t.name == name).map(Place::Trip)
    }

    /// A frame's input runs where its player lives. Between departure and
    /// arrival there is no world to examine or change on their behalf.
    pub(super) fn with_player_level<R>(&mut self, name: &str, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        match self.place_of(name)? {
            Place::Here => Some(f(self)),
            Place::Level(i) => Some(self.with_level(i, f)),
            Place::Trip(_) => None,
        }
    }

    /// Whether player `id` is in the level swapped in.
    pub(super) fn plays_here(&self, id: PlayerId) -> bool {
        if id == PlayerId::HOST {
            return self.host_here();
        }
        self.agents.players.values().any(|b| b.active && b.id == id)
    }

    /// The IDs of the players in other levels and on trips, which new
    /// profiles mustn't take. While a background level is swapped in, the
    /// host's level is held aside by [`Game::with_level`], so this only adds
    /// IDs; the full set is taken again once the level is back.
    /// The same goes for [`super::agents::Agents::online_away`], the players
    /// in the game elsewhere.
    pub(super) fn refresh_away_ids(&mut self) {
        let away = self.levels.iter().flat_map(|l| l.players.values());
        let away: Vec<(PlayerId, bool)> =
            away.map(|b| (b.id, b.active)).chain(self.player_trips.iter().map(|t| (t.bot.id, true))).collect();
        if !self.unattended {
            self.agents.away_ids.clear();
            self.agents.online_away.clear();
        }
        self.agents.reserve_away(away);
    }

    /// All loaded sessions, including those in other levels and on trips.
    /// Saved profiles without a session live in `Agents::offline`.
    /// v1.12 Track 1: and those of a level held aside while another runs.
    pub(super) fn all_profiles(&self) -> Vec<(&String, &Bot)> {
        let mut all: Vec<(&String, &Bot)> = self.agents.players.iter().collect();
        for l in self.levels.iter().chain(&self.across.held) {
            all.extend(l.players.iter());
        }
        all.extend(self.player_trips.iter().map(|t| (&t.name, &t.bot)));
        all
    }

    /// v1.10 Track 1: every loaded session, wherever it is, to change (the
    /// permissions and game mode the host's settings give each player).
    pub(super) fn every_bot_mut(&mut self) -> impl Iterator<Item = (&String, &mut Bot)> {
        self.agents
            .players
            .iter_mut()
            .chain(self.levels.iter_mut().chain(&mut self.across.held).flat_map(|l| l.players.iter_mut()))
            .chain(self.player_trips.iter_mut().map(|t| (&t.name, &mut t.bot)))
    }

    /// A player that leaves the game (or the world closes) while in
    /// another level or on a trip comes back to the host's list of
    /// profiles, remembering its level ([`super::agents::Bot::dimension`]):
    /// a traveller at its destination, a mounted party back at the entrance.
    pub(super) fn bring_home(&mut self, name: &str) {
        if let Some(Place::Trip(i)) = self.place_of(name) {
            self.rollback_ride(i);
        }
        match self.place_of(name) {
            Some(Place::Here) => {
                if let Some(bot) = self.agents.players.get_mut(name) {
                    self.world.cancel_sign_edit(bot.id);
                    bot.agent.disconnect(&self.world, &mut self.mobs.entities);
                }
            }
            Some(Place::Level(i)) => {
                let d = self.levels[i].dimension;
                if let Some(mut bot) = self.levels[i].players.remove(name) {
                    let level = &mut self.levels[i];
                    level.world.cancel_sign_edit(bot.id);
                    bot.agent.disconnect(&level.world, &mut level.entities);
                    bot.dimension = Some(d);
                    self.agents.players.insert(name.to_owned(), bot);
                }
            }
            Some(Place::Trip(i)) => {
                let trip = self.player_trips.remove(i);
                let mut bot = trip.bot;
                bot.dimension = (trip.to != self.dimension).then_some(trip.to);
                self.agents.players.insert(trip.name, bot);
            }
            _ => {}
        }
        self.refresh_away_ids();
    }

    /// A returning player whose profile is in another level than the
    /// host's goes back into it (`PlayerList.placeNewPlayer` reads the
    /// player's `Dimension`). Returns the level it plays in.
    pub(super) fn place_returning_guest(&mut self, name: &str) -> Dimension {
        let Some(bot) = self.agents.players.get(name) else { return self.dimension };
        let d = bot.dimension.unwrap_or(self.dimension);
        let listen = bot.active && bot.lan_guest;
        // A login occurs before the next world tick. Capture events even
        // when the level hasn't yet sent any network snapshots.
        if d == self.dimension || !self.keeps_levels() || !self.runs_levels() {
            if listen {
                self.audio.tap.get_or_insert_with(Vec::new);
            }
            if d == self.dimension {
                self.agents.players.get_mut(name).unwrap().dimension = None;
            }
            return self.dimension;
        }
        let i = self.open_level(d);
        if let Some(mut bot) = self.agents.players.remove(name) {
            bot.agent.session.player.vehicle = self.levels[i].entities.resume_vehicle(bot.id);
            if listen {
                self.levels[i].tap.get_or_insert_with(Vec::new);
            }
            self.levels[i].players.insert(name.to_owned(), bot);
        }
        self.refresh_away_ids();
        d
    }

    /// As the host travels from `from` to `to`: the players playing in
    /// the level left stay in it (`left`, its players), and profiles that
    /// left the game there keep it as theirs. Without
    /// the level left kept (`keep`), everyone comes, as before v1.10. The
    /// players already in the level arrived at play on with the host.
    pub(super) fn part_players(
        &mut self,
        left: &mut std::collections::BTreeMap<String, Bot>,
        from: Dimension,
        to: Dimension,
        keep: bool,
    ) {
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            bot.dimension = None;
        }
        for (name, mut bot) in std::mem::take(left) {
            if keep && bot.active {
                bot.dimension = Some(from);
                left.insert(name, bot);
                continue;
            }
            if bot.active {
                bot.follows_host = true;
                bot.dimension = None;
                // `teleportSpectators` ends the view through the host.
                if bot.agent.session.camera == Some(Camera::Player(PlayerId::HOST)) {
                    bot.agent.session.reset_camera();
                }
            } else if bot.dimension.get_or_insert(from) == &to {
                bot.dimension = None;
            }
            self.agents.players.insert(name, bot);
        }
        // The IDs are reserved again once `left` is a background level
        // ([`Game::switch_dimension`]).
    }

    /// Takes player `name` out of the level swapped in, on a trip to `to`.
    pub(super) fn depart_player(&mut self, name: &str, to: Dimension, route: TripRoute) {
        self.depart_traveller(name, to, route, None);
    }

    fn depart_traveller(&mut self, name: &str, to: Dimension, route: TripRoute, ride: Option<vehicles::Ride>) {
        // Queued actions belong to the level the player is leaving.
        if self.agents.players.get(name).is_some_and(|b| !b.agent.events.is_empty()) {
            self.agent_sounds();
        }
        let Some(mut bot) = self.agents.players.remove(name) else { return };
        bot.elytra_sound.interrupt();
        if self.unattended || self.split.follow.iter().any(|n| n == name) {
            self.sync_listeners();
        }
        bot.agent.leave_level(&mut self.mobs.entities);
        self.world.cancel_sign_edit(bot.id);
        if bot.lan_guest {
            self.lan.forget_menu(name);
        } else {
            self.pads.forget_menu(name);
        }
        bot.clicked_portal = None;
        bot.gateway = None;
        bot.agent.session.vitals.depart(match route {
            TripRoute::Portal(Route::Nether(_) | Route::NetherAt(..)) => self.gamerules.nether_portal_keeps_fall(),
            TripRoute::At { .. } => true,
            _ => false,
        });
        bot.dimension = Some(to);
        // A mounted traveller is saved with the parked vehicle instead.
        let waiting_at = match route {
            TripRoute::Portal(Route::Nether(trip) | Route::NetherAt(_, trip)) => {
                trip.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
            }
            TripRoute::Portal(Route::EndSpawn { .. }) => super::portal_travel::end_spawn_arrival(),
            TripRoute::Portal(Route::At { pos, .. }) | TripRoute::At { pos } | TripRoute::Pearl { pos } => pos,
            TripRoute::Home | TripRoute::Respawn => {
                let (home, _) = home_ground(&bot, to, self.world_spawn);
                home.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
            }
            TripRoute::SharedSpawn | TripRoute::Portal(Route::WorldSpawn { .. }) => {
                self.world_spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
            }
        };
        bot.agent.session.player.pos = waiting_at;
        bot.agent.previous_pos = waiting_at;
        log::info!("{name} travels to the {}", to.name());
        self.player_trips.push(PlayerTrip {
            name: name.to_owned(),
            bot,
            to,
            route,
            needs_welcome: true,
            ride,
            credits: None,
        });
        self.refresh_away_ids();
    }

    /// After the levels have ticked: the travellers whose destination's
    /// ground has loaded arrive there, each in its own level.
    pub(super) fn resolve_player_trips(&mut self) {
        if !self.runs_levels() {
            return;
        }
        let mut i = 0;
        while i < self.player_trips.len() {
            let trip = &self.player_trips[i];
            if trip.credits.is_some() || trip.ride.is_some_and(|ride| ride.owner != trip.bot.id) {
                i += 1;
                continue;
            }
            // A command can change the destination while the player is
            // watching the credits or waiting for a column to arrive.
            let trip = &mut self.player_trips[i];
            let to = match trip.route {
                TripRoute::Respawn | TripRoute::Home => {
                    trip.bot.agent.session.respawn_dimension(self.world_spawn_dimension)
                }
                TripRoute::SharedSpawn | TripRoute::Portal(Route::WorldSpawn { .. }) => self.world_spawn_dimension,
                _ => trip.to,
            };
            if trip.to != to {
                let cell = match trip.route {
                    TripRoute::Respawn | TripRoute::Home => home_ground(&trip.bot, to, self.world_spawn).0,
                    _ => self.world_spawn,
                };
                trip.retarget(to, cell);
            }
            let arrived = if to == self.dimension {
                self.arrive_player(i)
            } else {
                let l = self.open_level(to);
                self.with_level(l, |g| g.arrive_player(i))
            };
            if !arrived {
                i += 1;
            }
        }
    }

    /// Trip `i` arrives in the level swapped in, if its ground has loaded
    /// (held loading meanwhile, as an entity's trip's is).
    fn arrive_player(&mut self, i: usize) -> bool {
        if let Some(ride) = self.player_trips[i].ride {
            return self.arrive_riders(i, ride);
        }
        let route = self.player_trips[i].route;
        let (target, r) = match route {
            TripRoute::Portal(route) => self.trip_ground(&route),
            TripRoute::Respawn | TripRoute::Home => {
                home_ground(&self.player_trips[i].bot, self.dimension, self.world_spawn)
            }
            TripRoute::SharedSpawn => (self.world_spawn, 0),
            TripRoute::At { pos } | TripRoute::Pearl { pos } => (pos.floor().as_ivec3(), 0),
        };
        if !self.ground_loaded(target, r) {
            self.hold_ground(target, r);
            return false;
        }
        let yaw = self.player_trips[i].bot.agent.session.player.yaw;
        let spectates = self.player_trips[i].bot.agent.session.mode == voxelcraft::rules::GameMode::Spectator;
        let (pos, vel, turn, ticket) = match route {
            // `EndPortalBlock.getPortalDestination`: a `ServerPlayer` comes
            // out a block below any other entity, and a spectator finds the
            // platform as it is.
            TripRoute::Portal(Route::EndSpawn { vel }) => {
                if !spectates {
                    self.build_end_platform();
                }
                let at = super::portal_travel::end_spawn_arrival() - DVec3::Y;
                (at, vel, std::f32::consts::PI - yaw, Some(at.floor().as_ivec3()))
            }
            TripRoute::Portal(mut portal) => match self.route_exit(&mut portal, (0.6, 1.8), yaw) {
                Some((pos, vel, turn, at)) => (pos, vel, turn, Some(at.unwrap_or(pos.floor().as_ivec3()))),
                None => {
                    self.player_trips[i].route = TripRoute::Portal(portal);
                    return false;
                }
            },
            TripRoute::Home => {
                // A living player leaving the End keeps a blocked point
                // and does not spend a charge. Only a death can do that.
                let session = &mut self.player_trips[i].bot.agent.session;
                let mode = session.mode;
                let own = session.resolve_spawn(&mut self.world, false);
                let pitch = session.take_respawn_pitch();
                if own.missing_bed {
                    let trip = &mut self.player_trips[i];
                    if self.pads.seated(&trip.name) {
                        trip.bot.view.bar.show(voxelcraft::text::Text::plain(super::dimension::NO_RESPAWN_BLOCK));
                    } else if let Some(peer) =
                        self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(trip.name.as_str()))
                    {
                        peer.chat(super::dimension::NO_RESPAWN_BLOCK);
                    }
                }
                let (at, facing, pitch) = if let Some(at) = own.position {
                    (at, own.yaw, pitch)
                } else if self.dimension == self.world_spawn_dimension {
                    let (yaw, pitch) = self.world_spawn_rotation();
                    (self.world_spawn_point(mode), yaw, pitch)
                } else {
                    let trip = &mut self.player_trips[i];
                    trip.route = TripRoute::SharedSpawn;
                    trip.retarget(self.world_spawn_dimension, self.world_spawn);
                    return false;
                };
                self.player_trips[i].bot.agent.session.player.pitch = pitch;
                (at, DVec3::ZERO, facing - yaw, None)
            }
            TripRoute::SharedSpawn => {
                let (facing, pitch) = self.world_spawn_rotation();
                let session = &mut self.player_trips[i].bot.agent.session;
                session.player.pitch = pitch;
                let mode = session.mode;
                (self.world_spawn_point(mode), DVec3::ZERO, facing - yaw, None)
            }
            TripRoute::Respawn => (target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), DVec3::ZERO, 0.0, None),
            TripRoute::At { pos } | TripRoute::Pearl { pos } => (pos, DVec3::ZERO, 0.0, None),
        };
        let trip = self.player_trips.remove(i);
        self.finish_player_trip(trip, pos, vel, turn, ticket);
        true
    }

    fn finish_player_trip(&mut self, trip: PlayerTrip, pos: DVec3, vel: DVec3, turn: f32, ticket: Option<IVec3>) {
        let route = trip.route;
        let mut bot = trip.bot;
        bot.dimension = self.unattended.then_some(self.dimension);
        let cli = !bot.lan_guest && !self.pads.seated(&trip.name);
        bot.agent.session.protected_spawn = self.spawn_protection_for_connection(&trip.name, cli);
        {
            let p = &mut bot.agent.session.player;
            p.pos = pos;
            p.vel = vel;
            p.yaw += turn;
            p.enter_level();
            self.mobs.entities.seat_player(&self.world, p, bot.id);
        }
        let pos = bot.agent.session.player.pos;
        bot.agent.previous_pos = pos;
        bot.agent.session.vitals.arrive_at(pos.y);
        bot.view.arrive();
        bot.portal.arrived();
        bot.screen_respawn = route == TripRoute::Respawn && bot.agent.session.vitals.is_dead();
        let name = trip.name;
        // The first guest can arrive and play sounds before the network
        // has ever sent a snapshot for this level.
        if bot.lan_guest && bot.active {
            self.audio.tap.get_or_insert_with(Vec::new);
        }
        self.agents.players.insert(name.clone(), bot);
        if self.unattended || self.split.follow.contains(&name) {
            self.sync_listeners();
        }
        if let TripRoute::Pearl { pos } = route {
            // As a pearl landing in the player's own level
            // ([`Game::pearl_landed`]): the sound, then the damage.
            self.audio.play_event(voxelcraft::event_cues::Cue::PlayerTeleport, Some(pos), None);
            if let Some(bot) = self.agents.players.get_mut(&name) {
                bot.agent.pearl_teleport(pos, &mut self.mobs.entities);
            }
        }
        if let Some(at) = ticket {
            self.place_portal_ticket(at);
        }
        // `teleportCrossDimension`: `resetEmptyTime` in the new level.
        self.empty_time.reset();
        // A death still has to choose its actual block and facing. Send
        // that look from peer_respawn, never the look of a waiting body.
        if route != TripRoute::Respawn
            && let (Some(bot), Some(peer)) = (
                self.agents.players.get(&name),
                self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name.as_str())),
            )
        {
            peer.turn(bot.agent.session.player.yaw, bot.agent.session.player.pitch);
        }
        log::info!("{name} arrived in the {}", self.dimension.name());
        self.refresh_away_ids();
    }

    /// The level of player `name`'s respawn point, for one who leaves the
    /// End alive.
    pub(super) fn home_level(&self, name: &str) -> Dimension {
        self.agents
            .players
            .get(name)
            .map_or(self.world_spawn_dimension, |b| b.agent.session.respawn_dimension(self.world_spawn_dimension))
    }

    /// Every active player here travels independently while levels are kept.
    pub(super) fn travels_alone(&self, id: PlayerId) -> bool {
        id != PlayerId::HOST && self.keeps_levels() && self.agents.players.values().any(|b| b.id == id && b.active)
    }

    /// A command can recall several passengers to their original level.
    /// Rolling back the first passenger restores the whole party, so check
    /// where each rider actually is when their teleport takes effect.
    pub(super) fn send_player_to(&mut self, id: PlayerId, to: Dimension, pos: DVec3) {
        let Some(name) = self.agents.players.iter().find(|(_, b)| b.id == id).map(|(n, _)| n.clone()) else { return };
        if to != self.dimension {
            self.depart_player(&name, to, TripRoute::At { pos });
            return;
        }
        let bot = self.agents.players.get_mut(&name).unwrap();
        bot.agent.session.stop_riding(&mut self.mobs.entities);
        bot.agent.session.teleport_by_command(pos);
        bot.agent.previous_pos = pos;
        if bot.lan_guest
            && let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name.as_str()))
        {
            let player = &bot.agent.session.player;
            peer.turn(player.yaw, player.pitch);
        }
    }

    /// Each player's own portals in the level swapped in,
    /// after their move: `entityInside` marks their count (an End gateway
    /// that isn't cooling down lets them in), and `handlePortal` takes them
    /// through once it has run (`Player.getPortalWaitTime`, the
    /// `players_nether_portal_*_delay` rules).
    pub(super) fn guest_portals(&mut self) {
        if !self.keeps_levels() {
            return;
        }
        let names: Vec<String> = self.agents.players.iter().filter(|(_, b)| b.active).map(|(n, _)| n.clone()).collect();
        // One who left the game since clicked in vain.
        for bot in self.agents.players.values_mut().filter(|b| !b.active) {
            bot.clicked_portal = None;
        }
        let in_end = self.dimension == Dimension::End;
        let mut vehicles = Vec::new();
        for name in names {
            if self.take_portal_click(&name) {
                continue;
            }
            let Some(bot) = self.agents.players.get_mut(&name) else { continue };
            // `showEndCredits` sent last tick: the player leaves the level
            // while they roll, and comes back at its respawn point.
            if std::mem::take(&mut bot.credits_pending) {
                self.depart_player(&name, self.home_level(&name), TripRoute::Home);
                if let Some(trip) = self.player_trips.last_mut() {
                    trip.credits = Some(super::credits::GuestCredits::Network);
                }
                continue;
            }
            // An accepted gateway can come from a pearl while mounted.
            // Finish it before checking for new vehicle or foot contact.
            if let Some(entry) = bot.gateway.take() {
                self.guest_gateway(&name, entry);
                continue;
            }
            // Passengers never enter on foot, even if their own box hits
            // a gateway or the End exit before their vehicle does.
            if let Some(id) = bot.agent.session.player.vehicle {
                bot.portal.process(false, 0);
                if !vehicles.contains(&id) {
                    vehicles.push(id);
                    self.guest_vehicle_portal(id);
                }
                continue;
            }
            let s = &bot.agent.session;
            let touches = s.mode.uses_portals() && !s.vitals.is_dead();
            let aabb = s.player.collision_shape().aabb(s.player.pos);
            let mut inside = None;
            if touches {
                if let Some(cell) = touching(&self.world, aabb, Block::END_GATEWAY, (0.0, 1.0)) {
                    if s.sleeping.is_none() && s.player.vehicle.is_none() && self.mobs.entities.gateway_lets_in(cell) {
                        inside = Some((PortalKind::Gateway, cell));
                    }
                } else if let Some(cell) = touching(&self.world, aabb, Block::END_PORTAL, (6.0 / 16.0, 0.75)) {
                    // `EndPortalBlock.entityInside`: in the End, a player
                    // who hasn't seen the credits gets them at once.
                    if in_end && !bot.seen_credits {
                        bot.seen_credits = true;
                        if !bot.lan_guest {
                            // A CLI agent has no screen or button to skip
                            // the roll. Only a controller's own view waits.
                            self.depart_player(&name, self.home_level(&name), TripRoute::Home);
                            if self.pads.seated(&name)
                                && let Some(trip) = self.player_trips.last_mut().filter(|t| t.name == name)
                            {
                                trip.credits = Some(super::credits::GuestCredits::Controller(0.0));
                            }
                            continue;
                        }
                        bot.credits_pending = true;
                        bot.agent.hold(Default::default(), false, false);
                        if let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name.as_str()))
                        {
                            peer.show(json!(["credits"]));
                        }
                        continue;
                    }
                    inside = Some((PortalKind::End, cell));
                } else if let Some(cell) = touching(&self.world, aabb, Block::NETHER_PORTAL, (0.0, 1.0)) {
                    inside = Some((PortalKind::Nether, cell));
                }
            }
            let bot = self.agents.players.get_mut(&name).unwrap();
            if let Some((kind, cell)) = inside {
                bot.portal.inside(kind, cell);
            }
            let s = &bot.agent.session;
            let allowed = !s.vitals.is_dead() && s.sleeping.is_none() && s.player.vehicle.is_none();
            let delay = self.gamerules.portal_delay_ticks(s.mode.invulnerable());
            let (pos, vel, yaw) = (s.player.pos, s.player.vel, s.player.yaw);
            let Some((kind, entry)) = bot.portal.process(allowed, delay) else { continue };
            match kind {
                PortalKind::Nether => {
                    // `ServerLevel.isAllowedToEnterPortal`.
                    if !self.gamerules.portal_allows_trip_from(self.dimension) {
                        continue;
                    }
                    let to = self.dimension.other();
                    let trip = self.nether_trip(to, entry, pos, vel, (0.6, 1.8));
                    self.depart_player(&name, to, TripRoute::Portal(Route::Nether(trip)));
                }
                PortalKind::End if in_end => self.depart_player(&name, self.home_level(&name), TripRoute::Home),
                PortalKind::End => {
                    let java_yaw = crate::knockback::java_yaw_degrees(yaw);
                    let vel = crate::world::portal::end_arrival_motion(vel, java_yaw);
                    self.depart_player(&name, Dimension::End, TripRoute::Portal(Route::EndSpawn { vel }));
                }
                PortalKind::Gateway => {
                    self.guest_gateway(&name, entry);
                }
            }
        }
    }

    /// The guest stays in this level and keeps motion and facing. A valid
    /// destination returns true even while its ticket loads the ground.
    pub(super) fn guest_gateway(&mut self, name: &str, entry: IVec3) -> bool {
        let Some(bot) = self.agents.players.get(name) else { return false };
        if bot.agent.session.vitals.is_dead() || bot.agent.session.sleeping.is_some() {
            return false;
        }
        let at = match self.guest_gateway_exit(entry) {
            GatewayExit::Gone => return false,
            GatewayExit::Waiting => {
                if let Some(bot) = self.agents.players.get_mut(name) {
                    bot.gateway = Some(entry);
                }
                return true;
            }
            GatewayExit::Ready(at) => at,
        };
        if let Some(bot) = self.agents.players.get_mut(name) {
            bot.gateway = None;
            bot.agent.session.stop_riding(&mut self.mobs.entities);
            bot.agent.session.player.pos = at;
            bot.agent.previous_pos = at;
            bot.agent.session.vitals.reset_fall_at(at.y);
        }
        self.place_portal_ticket(at.floor().as_ivec3());
        true
    }

    fn guest_gateway_exit(&mut self, entry: IVec3) -> GatewayExit {
        let Some((exit, kind)) = self.gateway_destination(entry) else { return GatewayExit::Gone };
        if !self.world.ground_loaded(exit, kind.radius()) {
            self.place_portal_ticket(exit);
            return GatewayExit::Waiting;
        }
        GatewayExit::Ready(self.finish_gateway(exit, kind))
    }

    /// A guest's client has finished the End credits (`PERFORM_RESPAWN`
    /// after `WinScreen`): their trip home goes on.
    pub(super) fn credits_done(&mut self, name: &str) {
        if let Some(trip) = self.player_trips.iter_mut().find(|t| t.name == name)
            && trip.credits == Some(super::credits::GuestCredits::Network)
        {
            trip.credits = None;
        }
    }

    /// v1.10 Track 1: a guest's death-screen respawn in another level than
    /// its respawn point's: the dead player goes there first
    /// (`PlayerList.respawn`). Returns whether it left.
    pub(super) fn respawn_elsewhere(&mut self, name: &str) -> bool {
        let Some(bot) = self.agents.players.get(name) else { return false };
        if !self.keeps_levels() || !bot.agent.session.vitals.is_dead() {
            return false;
        }
        let to = bot.agent.session.respawn_dimension(self.world_spawn_dimension);
        if to == self.dimension {
            return false;
        }
        self.depart_player(name, to, TripRoute::Respawn);
        true
    }

    /// v1.10 Track 1: pearls of guests that landed in another level than
    /// theirs (`ThrownEnderpearl.onHit` teleports the owner across): each
    /// owner still alive and awake goes there.
    pub(super) fn take_guest_pearl_trips(&mut self) {
        for (owner, to, pos) in std::mem::take(&mut self.guest_pearls) {
            let Some(name) = self.all_profiles().into_iter().find(|(_, b)| b.id == owner).map(|(n, _)| n.clone())
            else {
                continue;
            };
            let send = |g: &mut Self| {
                let ok = g.agents.players.get(&name).is_some_and(|b| {
                    b.active && !b.agent.session.vitals.is_dead() && b.agent.session.sleeping.is_none()
                });
                if ok && to != g.dimension {
                    g.depart_player(&name, to, TripRoute::Pearl { pos });
                }
            };
            match self.place_of(&name) {
                Some(Place::Here) if self.keeps_levels() => send(self),
                Some(Place::Level(i)) => self.with_level(i, send),
                _ => {}
            }
        }
    }
}
