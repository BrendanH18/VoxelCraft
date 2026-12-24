//! A mounted party travels as one vehicle. While the exit streams, the
//! source parks the original objects, including cargo and mob passengers.
//! There is no second copy in the entity arrival queue. Saving at that
//! point records the party back at the entrance, on its original seats.

use super::{Dimension, Game, GatewayExit, PlayerId, Route, TripRoute};
use crate::app::dimension::OwedPortal;
use crate::entity::portal_travel::Vehicle;
use crate::world::portal::PortalKind;
use glam::{DVec3, IVec3};

const DELAY: u16 = voxelcraft::lan::travel::PLAYER_PORTAL_COOLDOWN as u16;

#[derive(Clone, Copy)]
pub(super) struct Ride {
    /// The first rider's stable profile ID identifies this party. Vehicle
    /// numbers alone are local to a level and may coincide across levels.
    pub owner: PlayerId,
    from: Dimension,
    persistent: bool,
    vehicle: Vehicle,
    seat: DVec3,
    gateway: Option<IVec3>,
}

impl Game {
    /// One check per occupied vehicle, before the level moves its carts
    /// and mounts. A body in a portal which is only a passenger stays put.
    pub(super) fn guest_vehicle_portal(&mut self, id: u32) {
        let Some((kind, entry)) = self.vehicle_contact(id) else { return };
        let Some(vehicle) = self.mobs.entities.portal_vehicle(id) else { return };
        let riders = self.mobs.entities.vehicle_riders(id);
        let Some(&owner) = riders.first() else { return };
        if (self.host_here() && self.session.player.vehicle == Some(id))
            || self
                .agents
                .players
                .values()
                .any(|b| b.active && b.agent.session.player.vehicle == Some(id) && !riders.contains(&b.id))
        {
            return;
        }
        let mut party = Vec::with_capacity(riders.len());
        for &player in &riders {
            // Never split a ride with the host, an absent player or a
            // mismatched seat. The host has a different arrival path.
            let Some((name, b)) = self.agents.players.iter().find(|(_, b)| b.active && b.id == player) else {
                return;
            };
            let s = &b.agent.session;
            if s.player.vehicle != Some(id)
                || !s.mode.uses_portals()
                || s.vitals.is_dead()
                || s.sleeping.is_some()
                || b.gateway.is_some()
            {
                return;
            }
            party.push((name.clone(), s.player.pos));
        }
        if kind == PortalKind::Gateway && !self.mobs.entities.gateway_lets_in(entry) {
            return;
        }
        // Vehicles have no player Nether delay. The cooldown is on the
        // vehicle itself, so changing riders or reloading cannot bypass it.
        if !self.mobs.entities.mark_ridden_portal(id, DELAY) {
            return;
        }
        let (to, route) = match kind {
            PortalKind::Nether => {
                let to = self.dimension.other();
                let trip = self.nether_trip(to, entry, vehicle.pos, vehicle.vel, vehicle.size);
                if !self.gamerules.portal_allows_trip_from(self.dimension) {
                    self.owe_portal(OwedPortal { target: trip.target, along_x: trip.along_x });
                    return;
                }
                (to, Route::Nether(trip))
            }
            PortalKind::End => {
                let (to, route) = self.entity_end_trip(vehicle.vel, vehicle.yaw);
                // Entity.canTeleport checks every direct player passenger
                // on an End -> Overworld trip. No passenger starts credits.
                if self.dimension == Dimension::End
                    && to == Dimension::Overworld
                    && party.iter().any(|(name, _)| !self.agents.players[name].seen_credits)
                {
                    return;
                }
                (to, route)
            }
            PortalKind::Gateway => {
                if self.gateway_destination(entry).is_none() {
                    return;
                }
                (self.dimension, Route::At { pos: vehicle.pos, vel: vehicle.vel, linked_gateway: false })
            }
        };
        // Leave-level cleanup releases the player's handle, but cannot
        // dismount a parked passenger or transfer items to the wrong level.
        if !self.mobs.entities.park_riders(id, &riders) {
            return;
        }
        let persistent = self.world.writes_records();
        let gateway = (kind == PortalKind::Gateway).then_some(entry);
        for (name, seat) in party {
            let ride = Ride { owner, from: self.dimension, persistent, vehicle, seat, gateway };
            self.depart_traveller(&name, to, TripRoute::Portal(route), Some(ride));
        }
    }

    /// Player profiles and their seats must refer to the same dimension
    /// even on a save taken while an exit portal is still loading.
    pub(in crate::app) fn parked_ride_origin(&self, player: PlayerId) -> Option<(Dimension, DVec3)> {
        let ride = self.player_trips.iter().find(|trip| trip.bot.id == player)?.ride?;
        Some((ride.from, ride.seat))
    }

    /// Restore everyone before disconnecting, killing or redirecting a
    /// passenger. The normal operation can now release just that seat.
    pub(in crate::app) fn rollback_ride(&mut self, i: usize) -> bool {
        let Some(ride) = self.player_trips[i].ride else { return false };
        let host = self.host_dimension_now();
        let (entities, players) = if self.dimension == ride.from {
            (&mut self.mobs.entities, &mut self.agents.players)
        } else {
            let mut levels = self.levels.iter_mut().chain(&mut self.across.held);
            let Some(level) = levels.find(|l| l.dimension == ride.from) else { return false };
            (&mut level.entities, &mut level.players)
        };
        let vehicle = entities.resume_vehicle(ride.owner);
        for trip in self.player_trips.extract_if(.., |t| t.ride.is_some_and(|r| r.owner == ride.owner)) {
            let mut bot = trip.bot;
            let pos = trip.ride.unwrap().seat;
            bot.dimension = (ride.from != host).then_some(ride.from);
            bot.agent.session.player.vehicle = vehicle;
            bot.agent.session.player.pos = pos;
            bot.agent.previous_pos = pos;
            bot.agent.session.vitals.arrive_at(pos.y);
            bot.portal.arrived();
            bot.view.arrive();
            players.insert(trip.name, bot);
        }
        self.refresh_away_ids();
        true
    }

    /// Called on the destination after all levels have ticked. Only the
    /// first seat resolves the exit, applies its turn and places a ticket.
    pub(super) fn arrive_riders(&mut self, i: usize, ride: Ride) -> bool {
        let TripRoute::Portal(mut route) = self.player_trips[i].route else { return self.rollback_ride(i) };
        // A dedicated server can also run with no settings file. Keep a
        // saved ride out of a level whose region store failed to open.
        if !self.keeps_levels() || (ride.persistent && !self.world.writes_records()) {
            return self.rollback_ride(i);
        }
        let v = ride.vehicle;
        let (id, pos, turn, ticket) = if let Some(entry) = ride.gateway {
            let pos = match self.guest_gateway_exit(entry) {
                GatewayExit::Waiting => {
                    // The party no longer supplies a player loading radius.
                    self.hold_ground(entry, 0);
                    return false;
                }
                GatewayExit::Gone => return self.rollback_ride(i),
                GatewayExit::Ready(at) => at,
            };
            let id = self.mobs.entities.resume_vehicle_at(ride.owner, pos - v.pos);
            (id, pos, 0.0, None)
        } else {
            let (target, r) = self.trip_ground(&route);
            if !self.ground_loaded(target, r) {
                self.hold_ground(target, r);
                return false;
            }
            let Some((pos, vel, turn, at)) = self.route_exit(&mut route, v.size, v.yaw) else {
                self.player_trips[i].route = TripRoute::Portal(route);
                return false;
            };
            let id = if self.dimension == ride.from {
                // /setworldspawn can point back into the very same End.
                self.mobs.entities.resume_vehicle_at(ride.owner, pos - v.pos)
            } else {
                // The source can be the host level held aside by with_level.
                let mut levels = self.levels.iter_mut().chain(&mut self.across.held);
                let Some(from) = levels.find(|l| l.dimension == ride.from) else { return false };
                self.mobs.entities.transfer_vehicle(&mut from.entities, ride.owner, pos, vel, turn)
            };
            (id, pos, turn, at)
        };
        let Some(id) = id else { return self.rollback_ride(i) };
        self.mobs.entities.mark_ridden_portal(id, DELAY);
        self.place_portal_ticket(ticket.unwrap_or_else(|| pos.floor().as_ivec3()));
        let party: Vec<_> =
            self.player_trips.extract_if(.., |t| t.ride.is_some_and(|r| r.owner == ride.owner)).collect();
        for mut trip in party {
            trip.bot.agent.session.player.vehicle = Some(id);
            self.finish_player_trip(trip, pos, DVec3::ZERO, turn, None);
        }
        true
    }
}
