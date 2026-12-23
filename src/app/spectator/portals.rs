//! A spectator's click on a portal. It never travels by touch (`noPhysics`:
//! no `entityInside`), but `ServerPlayerGameMode.useItemOn` of Java 26.4.1
//! asks the clicked `Portal` block for its destination and goes there at
//! once: through a Nether portal only to one that is there already, into
//! the End without building its platform, out of it to the respawn point
//! without the credits, and through an End gateway to its exit.

use glam::IVec3;

use super::super::dimension::{Arrival, java_size};
use super::super::guest_travel::TripRoute;
use super::super::portal_travel::Route;
use super::super::{Game, GameMode, server_lists};
use crate::world::block::Block;
use crate::world::portal::{PortalKind, PortalTrip, end_arrival_motion};
use crate::world::terrain::Dimension;
use voxelcraft::resource_pack::lang;
use voxelcraft::session::PlayerSession;

fn cannot_teleport() -> String {
    lang::text("spectator.cannot_teleport", "Unable to teleport. The other side is not generated yet.").into_owned()
}

/// `setCamera(player)`: back to its own eyes.
fn see_for_itself(session: &mut PlayerSession) {
    session.camera = None;
    session.player.spectated_eye = None;
}

impl Game {
    fn portal_at(&self, cell: IVec3) -> Option<PortalKind> {
        match self.world.get_block(cell)? {
            b if b.is_nether_portal() => Some(PortalKind::Nether),
            Block::END_PORTAL => Some(PortalKind::End),
            Block::END_GATEWAY => Some(PortalKind::Gateway),
            _ => None,
        }
    }

    /// The portal block `session`'s crosshair is on.
    pub(super) fn spectator_portal(&self, session: &PlayerSession) -> Option<IVec3> {
        let (cell, _) = session.block_target(&self.world)?;
        self.portal_at(cell).map(|_| cell)
    }

    /// A spectator's click with nothing before the block, `who` as in
    /// [`Game::spectator_use`]. True if a portal took it.
    pub(super) fn spectator_click_portal(&mut self, who: Option<&str>) -> bool {
        let session = match who {
            None => &self.session,
            Some(name) => &self.agents.players[name].agent.session,
        };
        let Some(cell) = self.spectator_portal(session) else { return false };
        // `ServerLevel.mayInteract`; the hands tell about spawn protection.
        let protected = session.protected_spawn.is_some_and(|(spawn, radius)| {
            server_lists::under_spawn_protection(cell, spawn, radius, true, true, false)
        });
        if protected || !self.world.border.contains_block(cell) {
            return false;
        }
        match who {
            None if self.lan.client.is_none() => self.host_clicks_portal(cell),
            None => {}
            // With the others' portals, once their input is done.
            Some(name) => {
                if let Some(bot) = self.agents.players.get_mut(name) {
                    bot.clicked_portal = Some(cell);
                }
            }
        }
        true
    }

    /// `NetherPortalBlock.getPortalDestination` for a spectator: `None`
    /// without a portal on the other side.
    fn spectator_nether_trip(&self, session: &PlayerSession, entry: IVec3) -> Option<(Dimension, PortalTrip)> {
        let to = self.dimension.other();
        let p = &session.player;
        let mut trip = self.nether_trip(to, entry, p.pos, p.vel, java_size(p.collision_shape()));
        trip.spectator = true;
        self.portal_near(to, trip.target).then_some((to, trip))
    }

    fn host_clicks_portal(&mut self, cell: IVec3) {
        let Some(kind) = self.portal_at(cell) else { return };
        match kind {
            PortalKind::Nether => {
                let Some((to, trip)) = self.spectator_nether_trip(&self.session, cell) else {
                    return self.show_popup(&cannot_teleport());
                };
                see_for_itself(&mut self.session);
                // `ServerLevel.isAllowedToEnterPortal`.
                if self.gamerules.portal_allows_trip_from(self.dimension) {
                    self.depart(to, Arrival::Portal(trip));
                }
            }
            PortalKind::End => {
                see_for_itself(&mut self.session);
                self.through_end_portal();
            }
            PortalKind::Gateway => {
                if self.dimension == Dimension::End {
                    self.enter_gateway(cell);
                }
                match self.arrival {
                    Some(_) => see_for_itself(&mut self.session),
                    None => self.show_popup(&cannot_teleport()),
                }
            }
        }
    }

    /// The portal player `name` clicked since the last tick, if any: a
    /// guest goes through it as the host does. A split-screen or agent
    /// player shares the host's level, so it only takes a gateway, which
    /// stays in the End.
    pub(in crate::app) fn take_portal_click(&mut self, name: &str) -> bool {
        let Some(bot) = self.agents.players.get_mut(name) else { return false };
        let Some(cell) = bot.clicked_portal.take() else { return false };
        let alone = bot.lan_guest;
        if bot.agent.session.mode != GameMode::Spectator {
            return false;
        }
        let Some(kind) = self.portal_at(cell) else { return false };
        let route = match kind {
            PortalKind::Gateway => {
                let there = match self.dimension {
                    Dimension::End => self.gateway_leads(cell),
                    _ => false,
                };
                if !there {
                    self.refuse_portal(name);
                    return true;
                }
                if !self.guest_gateway(name, cell)
                    && let Some(bot) = self.agents.players.get_mut(name)
                {
                    bot.gateway = Some(cell);
                }
                None
            }
            _ if !alone => return true,
            PortalKind::Nether => {
                let Some((to, trip)) = self.spectator_nether_trip(&self.agents.players[name].agent.session, cell)
                else {
                    self.refuse_portal(name);
                    return true;
                };
                let allowed = self.gamerules.portal_allows_trip_from(self.dimension);
                allowed.then_some((to, TripRoute::Portal(Route::Nether(trip))))
            }
            PortalKind::End if self.dimension == Dimension::End => Some((Dimension::Overworld, TripRoute::Home)),
            PortalKind::End => {
                let p = &self.agents.players[name].agent.session.player;
                let vel = end_arrival_motion(p.vel, crate::knockback::java_yaw_degrees(p.yaw));
                Some((Dimension::End, TripRoute::Portal(Route::EndSpawn { vel })))
            }
        };
        if let Some(bot) = self.agents.players.get_mut(name) {
            see_for_itself(&mut bot.agent.session);
        }
        if let Some((to, route)) = route {
            self.depart_player(name, to, route);
        }
        true
    }

    /// Whether the End gateway at `cell` has an exit, or a place for one.
    fn gateway_leads(&self, cell: IVec3) -> bool {
        let Some(fight) = &self.mobs.entities.fight else { return false };
        fight.gateway_exit(cell).is_some()
            || self.world.return_gateway_exit(cell).is_some()
            || self.world.generator.end().is_some()
    }

    fn refuse_portal(&mut self, name: &str) {
        let text = cannot_teleport();
        if self.agents.players.get(name).is_some_and(|b| b.lan_guest) {
            self.lan.show_overlay(name, &text);
        } else {
            self.pad_message(name, text);
        }
    }
}
