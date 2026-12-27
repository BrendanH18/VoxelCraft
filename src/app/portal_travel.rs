//! v1.0 final Track F2: mobs, items, projectiles, minecarts and boats
//! through Nether portals, End portals and End gateways, and the host's
//! vehicle taking them with it.
//!
//! [`crate::entity::portal_travel`] takes an entity that goes out of the
//! level. An End gateway always leads within that same level.
//! Bound for another dimension it is a [`PortalArrival`] until it gets
//! there. v1.0 final F11: the destination runs whether or not the host is
//! in it ([`super::levels`]), so that is at once, or as soon as the ground
//! around its arrival has streamed in (held by a loading ticket; Java loads
//! it at once): it makes the arrival Java makes (`PortalForcer`'s search
//! finds, or `createPortal` builds, the exit portal), joins the level with
//! a `PORTAL` ticket that keeps it moving there for 300 ticks, and if its
//! chunk unloads it goes to the chunk's region record as any other entity
//! does. A traveller in transit when the game saves is kept in the root
//! level file (`portal_arrivals`), as Track F2's waiting travellers were;
//! one from an older save arrives once its dimension loads.

use glam::{DVec3, IVec3};

use crate::entity::Entities;
use crate::entity::portal_travel::{Departure, PortalBatch, PortalMove};
use crate::world::block::Block;
use crate::world::portal::{PortalKind, PortalTrip};
use crate::world::region::Props;
use crate::world::terrain::Dimension;

use super::Game;
use super::dimension::{Arrival, OwedPortal};

/// The root level file's key for [`PortalArrival`]s, written only when
/// some are waiting.
pub(super) const PORTAL_ARRIVALS_KEY: &str = "portal_arrivals";
/// The host has no entity batch when travelling on foot.
pub(super) const HOST_GATEWAY_KEY: &str = "host_gateway";
/// v1.0 second gap round R8b: a falling block's batch keys: its entry of
/// the level's `falling` property and of `falling_motion`.
const FALLING_KEY: &str = "falling_block";
const FALLING_MOTION_KEY: &str = "falling_block_motion";

/// At most this many travellers wait; later ones stay where they are.
const MAX_PORTAL_ARRIVALS: usize = 4096;

/// How `TheEndGatewayBlockEntity.getPortalPosition` uses the destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GatewayKind {
    /// A generated return gateway leads to this exact block's bottom centre.
    Exact,
    /// Find a place to stand near a previously linked gateway.
    Linked,
    /// Build and link a new gateway, with an island if the search found void.
    New { entry: IVec3, island: Option<IVec3> },
}

impl GatewayKind {
    pub(super) fn radius(self) -> i32 {
        match self {
            Self::Exact => 0,
            Self::Linked | Self::New { island: None, .. } => 6,
            Self::New { island: Some(_), .. } => 16,
        }
    }

    /// Keep the original exact and linked saves. Only a first trip needs
    /// the entry and, over the void, the separate island origin.
    fn write(self, v: &mut serde_json::Value) {
        match self {
            Self::Exact => {}
            Self::Linked => v["linked_gateway"] = true.into(),
            Self::New { entry, island } => {
                v["gateway_entry"] = serde_json::json!(entry.to_array());
                if let Some(origin) = island {
                    v["gateway_island"] = serde_json::json!(origin.to_array());
                }
            }
        }
    }

    fn read(v: &serde_json::Value, to: Dimension) -> Self {
        if v["linked_gateway"].as_bool() == Some(true) {
            Self::Linked
        } else if to == Dimension::End
            && let Some(entry) = read_i3(&v["gateway_entry"])
        {
            Self::New { entry, island: read_i3(&v["gateway_island"]) }
        } else {
            Self::Exact
        }
    }
}

/// Where a traveller to another dimension comes out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Route {
    /// Through a Nether portal: the exit portal around the trip's target
    /// (found or built), at the same place in it.
    Nether(PortalTrip),
    /// The exit portal the search found at this cell, outside the loaded area.
    NetherAt(IVec3, PortalTrip),
    /// Into the End: the obsidian platform, facing west, with this motion.
    EndSpawn { vel: DVec3 },
    /// Out of the End: the world spawn's top (`Entity.adjustSpawnLocation`).
    WorldSpawn { vel: DVec3 },
    /// An exact position, or the bottom centre of a gateway whose landing
    /// still needs to be prepared once the surrounding ground has loaded.
    At { pos: DVec3, vel: DVec3, gateway: GatewayKind },
}

impl Route {
    pub(super) fn exact(pos: DVec3, vel: DVec3) -> Self {
        Self::At { pos, vel, gateway: GatewayKind::Exact }
    }

    fn gateway(exit: IVec3, gateway: GatewayKind, vel: DVec3) -> Self {
        Self::At { pos: exit.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), vel, gateway }
    }
}

/// A traveller waiting for its dimension to load.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PortalArrival {
    pub to: Dimension,
    pub route: Route,
    /// The root entity's `EntityDimensions` and yaw as it left.
    pub width: f64,
    pub height: f64,
    pub yaw: f32,
    pub batch: PortalBatch,
}

impl PortalArrival {
    /// Gateways stay in their level. A trip out of the End can be
    /// redirected back there by /setworldspawn while it waits.
    fn keeps_ids_in(&self, level: Dimension) -> bool {
        match self.route {
            Route::At { .. } => self.to == level,
            Route::WorldSpawn { .. } => level == Dimension::End,
            _ => false,
        }
    }
}

/// A save without region records has no `entity_ids` counters. Reserve
/// the queue's local IDs before the host can reclaim the last batch or
/// another entity can spawn while the exit loads.
pub(super) fn reserve_arrival_ids(arrivals: &[PortalArrival], level: Dimension, entities: &mut Entities) {
    for arrival in arrivals.iter().filter(|a| a.keeps_ids_in(level)) {
        entities.reserve_portal_ids(&arrival.batch);
    }
}

fn v3(v: DVec3) -> serde_json::Value {
    serde_json::json!([v.x, v.y, v.z])
}

fn read_v3(v: &serde_json::Value) -> Option<DVec3> {
    Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?))
}

fn read_i3(v: &serde_json::Value) -> Option<IVec3> {
    let i = |n: &serde_json::Value| n.as_i64().and_then(|n| i32::try_from(n).ok());
    Some(IVec3::new(i(&v[0])?, i(&v[1])?, i(&v[2])?))
}

/// The [`PORTAL_ARRIVALS_KEY`] text: a JSON list.
pub(super) fn arrivals_text(arrivals: &[PortalArrival]) -> String {
    let one = |a: &PortalArrival| {
        let mut v = serde_json::json!({
            "to": a.to.name(),
            "width": a.width,
            "height": a.height,
            "yaw": a.yaw,
            "batch": a.batch.iter().map(|(k, v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
        });
        let trip = |v: &mut serde_json::Value, t: &PortalTrip| {
            v["target"] = serde_json::json!([t.target.x, t.target.y, t.target.z]);
            v["along_x"] = t.along_x.into();
            v["offset"] = v3(t.offset);
            v["vel"] = v3(t.vel);
        };
        match &a.route {
            Route::Nether(t) => {
                v["route"] = "nether".into();
                trip(&mut v, t);
            }
            Route::NetherAt(at, t) => {
                v["route"] = "nether".into();
                trip(&mut v, t);
                v["at"] = serde_json::json!([at.x, at.y, at.z]);
            }
            Route::EndSpawn { vel } => {
                v["route"] = "end_spawn".into();
                v["vel"] = v3(*vel);
            }
            Route::WorldSpawn { vel } => {
                v["route"] = "world_spawn".into();
                v["vel"] = v3(*vel);
            }
            Route::At { pos, vel, gateway } => {
                v["route"] = "at".into();
                v["pos"] = v3(*pos);
                v["vel"] = v3(*vel);
                gateway.write(&mut v);
            }
        }
        v
    };
    serde_json::Value::Array(arrivals.iter().map(one).collect()).to_string()
}

/// Reads [`arrivals_text`]; damaged entries are skipped.
pub(super) fn parse_arrivals(text: &str) -> Vec<PortalArrival> {
    let root: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let one = |v: &serde_json::Value| {
        // An in-flight entity is already absent from its source. Keep
        // the batch parked when its target pack is temporarily missing.
        let to = crate::world::custom_dimension::saved_reference(v["to"].as_str()?)?;
        let vel = read_v3(&v["vel"]).unwrap_or(DVec3::ZERO);
        let route = match v["route"].as_str()? {
            "nether" => {
                let trip = PortalTrip {
                    target: read_i3(&v["target"])?,
                    along_x: v["along_x"].as_bool().unwrap_or(true),
                    offset: read_v3(&v["offset"]).unwrap_or(DVec3::new(0.5, 0.0, 0.0)),
                    vel,
                    spectator: false,
                };
                match read_i3(&v["at"]) {
                    Some(at) => Route::NetherAt(at, trip),
                    None => Route::Nether(trip),
                }
            }
            "end_spawn" => Route::EndSpawn { vel },
            "world_spawn" => Route::WorldSpawn { vel },
            "at" => Route::At { pos: read_v3(&v["pos"])?, vel, gateway: GatewayKind::read(v, to) },
            _ => return None,
        };
        let batch: Props = v["batch"]
            .as_array()?
            .iter()
            .filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_str()?.to_string())))
            .collect();
        Some(PortalArrival {
            to,
            route,
            width: v["width"].as_f64().unwrap_or(0.6),
            height: v["height"].as_f64().unwrap_or(1.8),
            yaw: v["yaw"].as_f64().unwrap_or(0.0) as f32,
            batch: batch.into(),
        })
    };
    // A full queue can still have the host's vehicle saved after it.
    root.as_array().into_iter().flatten().filter_map(one).take(MAX_PORTAL_ARRIVALS + 1).collect()
}

/// `EndPortalBlock.getPortalDestination` for anything but a player: the
/// bottom centre of `ServerLevel.END_SPAWN_POINT`, a block above where a
/// player arrives (Java lowers only a `ServerPlayer` by one), so it drops
/// onto the platform.
pub(super) fn end_spawn_arrival() -> DVec3 {
    crate::world::end::SPAWN.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)
}

impl Game {
    /// The player position can be a temporary streaming target, even for
    /// another traveller ahead of the host. Resume the chosen exit itself.
    pub(super) fn saved_host_gateway(&self) -> Option<String> {
        let Arrival::Gateway { exit, kind, vel } = self.arrival? else { return None };
        if self.carried_vehicle.is_some() {
            return None;
        }
        let mut v = serde_json::json!({"exit": exit.to_array(), "vel": v3(vel)});
        kind.write(&mut v);
        Some(v.to_string())
    }

    pub(super) fn restore_host_gateway(&mut self, text: Option<&str>) {
        if self.arrival.is_some() || self.session.player.vehicle.is_some() || self.session.vitals.is_dead() {
            return;
        }
        let Some(text) = text else {
            // Before host_gateway, a pearl left only the loading position
            // and the block's cooldown. It bypassed the player's portal
            // processor. Never replay a trip to an already-linked island.
            if !self.portal_arrivals.iter().any(|a| a.to == self.dimension)
                && let Some((exit, kind @ GatewayKind::New { .. })) = self.legacy_gateway(self.session.player.pos, None)
            {
                self.arrival = Some(Arrival::Gateway { exit, kind, vel: DVec3::ZERO });
            }
            return;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return };
        let Some(exit) = read_i3(&v["exit"]) else { return };
        let kind = GatewayKind::read(&v, self.dimension);
        let vel = read_v3(&v["vel"]).unwrap_or_default();
        self.arrival = Some(Arrival::Gateway { exit, kind, vel });
    }

    /// v1.0 final Track F2: the travellers to save: those waiting, and the
    /// vehicle carrying the host while the host waits to arrive, routed as
    /// the host's arrival is.
    pub(super) fn saved_portal_arrivals(&self) -> Vec<PortalArrival> {
        let mut out = self.portal_arrivals.clone();
        if let Some(v) = &self.carried_vehicle {
            let route = match self.arrival {
                Some(Arrival::Portal(trip)) => Some((self.dimension, Route::Nether(trip))),
                Some(Arrival::PortalAt(at, trip)) => Some((self.dimension, Route::NetherAt(at, trip))),
                Some(Arrival::EndSpawn { .. }) => Some((Dimension::End, Route::EndSpawn { vel: v.vel })),
                Some(Arrival::SpawnTop { vel }) => Some((self.dimension, Route::WorldSpawn { vel })),
                Some(Arrival::Gateway { exit, kind, vel }) => Some((self.dimension, Route::gateway(exit, kind, vel))),
                _ => None,
            };
            let fallback = Route::exact(v.pos, DVec3::ZERO);
            let (to, route) = route.unwrap_or((self.dimension, fallback));
            out.push(PortalArrival { to, route, width: v.width, height: v.height, yaw: v.yaw, batch: v.batch.clone() });
        }
        out
    }

    /// `saved_portal_arrivals` appends the host's ride after the ordinary
    /// travellers. Put it back on the player arrival path before the queue
    /// runs, which would otherwise release its seats. Only a saved seat on
    /// the root in the host's own level can resume a trip.
    pub(super) fn restore_carried_vehicle(&mut self) {
        use crate::entity::PlayerId;
        let Some(a) = self.portal_arrivals.last().filter(|a| a.to == self.dimension) else { return };
        let mut saved = Entities::new(0);
        saved.load_props(&a.batch.iter().cloned().collect());
        let host = PlayerId::HOST;
        let Some(id) = saved.claim_rider(host).or_else(|| saved.mount_for_player(host)) else { return };
        let Some(mut v) = saved.portal_vehicle(id).filter(|_| !saved.vehicle_has_other_riders(id, host)) else {
            return;
        };
        let a = self.portal_arrivals.pop().unwrap();
        let (kind, arrival) = match a.route {
            Route::Nether(t) => (PortalKind::Nether, Arrival::Portal(t)),
            Route::NetherAt(at, t) => (PortalKind::Nether, Arrival::PortalAt(at, t)),
            Route::EndSpawn { vel } => {
                // The host's route stores the motion before the turn to
                // face west. A trader llama's own record omits motion.
                v.vel = vel;
                (PortalKind::End, Arrival::EndSpawn { vel })
            }
            Route::WorldSpawn { vel } => (PortalKind::End, Arrival::SpawnTop { vel }),
            Route::At { pos, gateway: GatewayKind::Exact, .. } if pos.abs_diff_eq(v.pos, 1e-6) => {
                // The source save in switch_dimension precedes the trip.
                // Restore there, even for a vehicle not centred on a block.
                self.arrive_with_vehicle(&a.batch, pos, v.vel, PortalMove::WithinLevel);
                return;
            }
            Route::At { pos, vel, gateway } => {
                let recovered = if gateway == GatewayKind::Exact {
                    saved.vehicle_aabb(id).and_then(|bounds| self.legacy_gateway(pos, Some(bounds)))
                } else {
                    None
                };
                let (exit, kind) = recovered.unwrap_or((pos.floor().as_ivec3(), gateway));
                (PortalKind::Gateway, Arrival::Gateway { exit, kind, vel })
            }
        };
        self.arrival = Some(arrival);
        self.carried_vehicle = Some(Departure {
            kind,
            entry: IVec3::ZERO,
            pos: v.pos,
            vel: v.vel,
            yaw: a.yaw,
            width: a.width,
            height: a.height,
            batch: a.batch,
        });
    }

    /// A first trip used to save the host at the exit, the ride one
    /// block above it, and neither entry nor island. Only recover from a
    /// single cooling gateway whose search gives that exact destination.
    fn legacy_gateway(&self, pos: DVec3, vehicle: Option<(DVec3, DVec3)>) -> Option<(IVec3, GatewayKind)> {
        // Reject ordinary positions before running the terrain search.
        let loading_cell = pos.floor();
        if self.dimension != Dimension::End || pos != loading_cell + DVec3::new(0.5, 0.0, 0.5) {
            return None;
        }
        let mut candidates = self.mobs.entities.gateways().list.iter().filter(|g| {
            let cell = g.pos.as_dvec3();
            g.cooling()
                && vehicle.is_none_or(|(min, max)| cell.cmplt(max).all() && (cell + DVec3::ONE).cmpgt(min).all())
        });
        let entry = candidates.next()?.pos;
        if candidates.next().is_some() {
            return None;
        }
        let (exit, kind) = self.gateway_target(entry)?;
        let expected = if vehicle.is_some() { loading_cell - DVec3::Y } else { loading_cell };
        (exit.as_dvec3() == expected).then_some((exit, kind))
    }

    /// The first passenger sets the vehicle's delay. Restore both ends of
    /// the ride even on rollback, before the first tick or a quick dismount.
    pub(super) fn arrive_with_vehicle(&mut self, batch: &PortalBatch, pos: DVec3, vel: DVec3, travel: PortalMove) {
        let entities = &mut self.mobs.entities;
        self.session.player.vehicle = entities.arrive_via(batch, pos, Some(vel), travel, true);
        if let Some(id) = self.session.player.vehicle {
            entities.mark_ridden_portal(id, voxelcraft::lan::travel::PLAYER_PORTAL_COOLDOWN as u16);
            entities.seat_player(&self.world, &mut self.session.player, crate::entity::PlayerId::HOST);
        }
    }

    /// `NetherPortalBlock.getPortalDestination`'s trip for a traveller of
    /// `width` by `height` at `pos` (moving at `vel`) leaving through the
    /// portal at `entry` for `to`: the scaled position at its own height,
    /// clamped to the world border, and where it stood in the portal.
    pub(super) fn nether_trip(
        &self,
        to: Dimension,
        entry: IVec3,
        pos: DVec3,
        vel: DVec3,
        (width, height): (f64, f64),
    ) -> PortalTrip {
        let target = self.portal_target(to, pos);
        let mut trip = PortalTrip::without_portal(target);
        if self.world.get_block(entry).is_some_and(|b| b.is_nether_portal()) {
            let (rect, along_x) = self.world.portal_rect(entry);
            trip.along_x = along_x;
            trip.offset = crate::world::portal::relative_position(rect, along_x, pos, width, height);
        }
        trip.vel = vel;
        trip
    }

    /// v1.0 final Track F2: each tick before the entities move, the host's
    /// entities' portal steps ([`crate::entity::Entities::portal_departures`]),
    /// and the trips of those that go. A LAN client's entities are the host's.
    pub(super) fn entity_portals(&mut self) {
        // v1.0 final F11: a background level's entities go whatever the
        // host is doing.
        if self.lan.client.is_some() || (!self.unattended && (self.arrival.is_some() || self.credits.is_some())) {
            return;
        }
        self.resolve_waiting();
        let nether_allowed = self.gamerules.portal_allows_trip_from(self.dimension);
        // Share the level's cooldowns with players, projectiles and falling blocks.
        let mut gateways = std::mem::take(self.mobs.entities.gateways_mut());
        let (mut departures, mut refused) =
            self.mobs.entities.portal_departures(&self.world, nether_allowed, &mut gateways);
        // v1.0 second gap round R8c: the fight's dragon fireballs.
        if let Some(fight) = &mut self.mobs.entities.fight
            && !fight.fireballs.is_empty()
        {
            let (gone, kept) = crate::entity::portal_travel::fight_fireball_departures(
                &self.world,
                &mut fight.fireballs,
                nether_allowed,
                &mut gateways,
            );
            departures.extend(gone);
            refused.extend(kept);
        }
        // v1.0 second gap round R8b: falling blocks, which the world keeps.
        let falling = self.world.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |cell| gateways.try_trigger(cell))
                .filter(|&(kind, cell)| kind != PortalKind::Gateway || gateways.leads(world, cell))
        });
        for (kind, entry, f) in falling {
            let feet = f.pos + DVec3::new(0.5, 0.0, 0.5);
            if kind == PortalKind::Nether && !nether_allowed {
                refused.push(crate::entity::portal_travel::Refused { entry, pos: feet });
                let motion = f.motion();
                self.world.arrive_falling(f, feet, motion, crate::entity::portal_travel::ENTITY_PORTAL_COOLDOWN);
                continue;
            }
            // R8c: crossing to or from the End, the old block finishes its
            // tick where it was (Java's End duplicate).
            if kind == PortalKind::End {
                self.world.finish_departed_falling(&f);
            }
            let (text, motion) = f.entry();
            let mut batch = vec![(FALLING_KEY.to_string(), text)];
            if !motion.is_empty() {
                batch.push((FALLING_MOTION_KEY.to_string(), motion));
            }
            departures.push(Departure {
                kind,
                entry,
                pos: feet,
                vel: f.motion(),
                yaw: 0.0,
                width: f64::from(0.98f32),
                height: f64::from(0.98f32),
                batch: batch.into(),
            });
        }
        *self.mobs.entities.gateways_mut() = gateways;
        // A refused trip still owes the Nether its exit portal, as the
        // host's does (v1.0 gap Track 8c).
        for r in refused {
            let trip = self.nether_trip(Dimension::Nether, r.entry, r.pos, DVec3::ZERO, (0.0, 0.0));
            self.owe_portal(OwedPortal { target: trip.target, along_x: trip.along_x });
        }
        for d in departures {
            self.send_through(d);
        }
    }

    /// v1.2 Track 4 (GEN-04c): right after the entities' tick, the shulker
    /// bullets that took a portal inside their own tick
    /// ([`crate::entity::Entities::bound_bullet_departures`]) go, in the
    /// tick they entered it, and Nether trips refused there owe the Nether
    /// its exit portal as [`Game::entity_portals`]' do.
    pub(super) fn bullet_portals(&mut self) {
        // As [`Game::entity_portals`]: no trips while the host arrives or
        // watches the credits (a bullet left bound flies on).
        if self.lan.client.is_some() || (!self.unattended && (self.arrival.is_some() || self.credits.is_some())) {
            return;
        }
        let (departures, refused) = self.mobs.entities.bound_bullet_departures();
        for r in refused {
            let trip = self.nether_trip(Dimension::Nether, r.entry, r.pos, DVec3::ZERO, (0.0, 0.0));
            self.owe_portal(OwedPortal { target: trip.target, along_x: trip.along_x });
        }
        for d in departures {
            self.send_through(d);
        }
    }

    /// An End portal takes a vehicle and its passengers to the same
    /// destination as an unoccupied entity. Beds and anchors do not apply.
    pub(super) fn entity_end_trip(&self, vel: DVec3, yaw: f32) -> (Dimension, Route) {
        if self.dimension == Dimension::End {
            (self.world_spawn_dimension, Route::WorldSpawn { vel })
        } else {
            let java_yaw = crate::knockback::java_yaw_degrees(yaw);
            (Dimension::End, Route::EndSpawn { vel: crate::world::portal::end_arrival_motion(vel, java_yaw) })
        }
    }

    /// Sends a departed entity on: through a gateway at once, or to wait
    /// for its dimension.
    fn send_through(&mut self, d: Departure) {
        let size = (d.width, d.height);
        let (to, route) = match d.kind {
            // R9: from the End too, a Nether portal leads to the Nether
            // (`NetherPortalBlock.getPortalDestination`).
            PortalKind::Nether => {
                let to = self.dimension.other();
                (to, Route::Nether(self.nether_trip(to, d.entry, d.pos, d.vel, size)))
            }
            PortalKind::End => self.entity_end_trip(d.vel, d.yaw),
            PortalKind::Gateway => {
                self.entity_through_gateway(d);
                return;
            }
        };
        if self.portal_arrivals.len() >= MAX_PORTAL_ARRIVALS {
            log::warn!("too many entities wait to arrive in other dimensions: this one stays");
            self.arrive_batch(&d.batch, d.pos, None, PortalMove::WithinLevel);
            return;
        }
        log::info!("an entity went through a portal to the {}", to.name());
        self.portal_arrivals.push(PortalArrival {
            to,
            route,
            width: d.width,
            height: d.height,
            yaw: d.yaw,
            batch: d.batch,
        });
    }

    /// `EndGatewayBlock.getPortalDestination` keeps motion and facing.
    /// A return gateway's exact exit can be far outside the loaded area.
    fn entity_through_gateway(&mut self, d: Departure) {
        if let Some((exit, kind)) = self.gateway_destination(d.entry) {
            if self.world.ground_loaded(exit, kind.radius()) {
                let pos = self.finish_gateway(exit, kind);
                self.arrive_batch(&d.batch, pos, Some(d.vel), PortalMove::WithinLevel);
                self.place_portal_ticket(pos.floor().as_ivec3());
                return;
            }
            if self.portal_arrivals.len() < MAX_PORTAL_ARRIVALS {
                self.place_portal_ticket(exit);
                self.portal_arrivals.push(PortalArrival {
                    to: self.dimension,
                    route: Route::gateway(exit, kind, d.vel),
                    width: d.width,
                    height: d.height,
                    yaw: d.yaw,
                    batch: d.batch,
                });
                return;
            }
        }
        self.arrive_batch(&d.batch, d.pos, Some(d.vel), PortalMove::WithinLevel);
    }

    /// All travellers consult the same level's saved links and generated
    /// return gateways. Only the built-in End can search for a missing exit.
    pub(super) fn gateway_destination(&self, entry: IVec3) -> Option<(IVec3, GatewayKind)> {
        if self.world.get_block(entry) != Some(Block::END_GATEWAY) {
            return None;
        }
        self.gateway_target(entry)
    }

    /// A live gateway, or one identified in a save before its column loads.
    fn gateway_target(&self, entry: IVec3) -> Option<(IVec3, GatewayKind)> {
        if let Some(exit) = self.mobs.entities.gateways().exit(entry) {
            return Some((exit, GatewayKind::Linked));
        }
        if let Some(exit) = self.world.return_gateway_exit(entry) {
            return Some((exit, GatewayKind::Exact));
        }
        let found = self.world.find_gateway_exit(entry)?;
        Some((found.exit, GatewayKind::New { entry, island: found.island }))
    }

    /// The destination's ground has loaded. Exact exits leave it untouched.
    pub(super) fn finish_gateway(&mut self, exit: IVec3, kind: GatewayKind) -> DVec3 {
        if kind == GatewayKind::Exact {
            return exit.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        }
        if let GatewayKind::New { island: Some(origin), .. } = kind {
            self.world.build_end_island(origin);
        }
        if self.dimension == Dimension::End && self.world.get_block(exit) != Some(Block::END_GATEWAY) {
            self.world.build_gateway(exit);
        }
        if let GatewayKind::New { entry, .. } = kind {
            self.mobs.entities.gateways_mut().link(entry, exit);
        }
        self.world.gateway_arrival(exit)
    }

    /// Arriving in a dimension, the travellers waiting for it come first,
    /// oldest first, each once the ground around its arrival has loaded.
    /// With `hold` the host waits, held there so it streams in, behind the
    /// arrival screen; without it (a world opened in the dimension they
    /// wait for) they arrive as their ground loads. Returns whether one is
    /// still waiting.
    pub(super) fn resolve_portal_arrivals(&mut self, hold: bool) -> bool {
        self.retarget_spawn_arrivals();
        loop {
            match self.resolve_portal_arrival(hold) {
                Some(true) => continue,
                Some(false) => return true,
                None => return false,
            }
        }
    }

    /// A world-spawn route uses the live spawn coordinates, so its
    /// level must follow them too. Never redirect a parked traveller
    /// into the fallback level just because the spawn pack is missing.
    pub(super) fn retarget_spawn_arrivals(&mut self) {
        if self.missing_world_spawn_dimension.is_some() {
            return;
        }
        for arrival in &mut self.portal_arrivals {
            if matches!(arrival.route, Route::WorldSpawn { .. }) {
                arrival.to = self.world_spawn_dimension;
            }
        }
    }

    /// The first traveller waiting for this dimension: `Some(true)` if it
    /// arrived, `Some(false)` if it waits for its ground, `None` if none waits.
    fn resolve_portal_arrival(&mut self, hold: bool) -> Option<bool> {
        let i = self.portal_arrivals.iter().position(|a| a.to == self.dimension)?;
        let a = self.portal_arrivals[i].clone();
        let (target, r) = self.trip_ground(&a.route);
        if !self.ground_loaded(target, r) {
            // v1.0 final F11: Java loads the destination at once; here a
            // loading ticket holds it while it streams in.
            self.hold_ground(target, r);
            if hold {
                self.session.player.pos = target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                self.session.player.vel = DVec3::ZERO;
            }
            return Some(false);
        }
        let mut route = a.route;
        let Some((pos, vel, turn, ticket_at)) = self.route_exit(&mut route, (a.width, a.height), a.yaw) else {
            self.portal_arrivals[i].route = route;
            return Some(false);
        };
        self.portal_arrivals.remove(i);
        let travel =
            if a.keeps_ids_in(self.dimension) { PortalMove::WithinLevel } else { PortalMove::AcrossLevels { turn } };
        self.arrive_batch(&a.batch, pos, Some(vel), travel);
        match (ticket_at, a.route) {
            (Some(at), _) => self.place_portal_ticket(at),
            (None, Route::At { .. }) => {}
            (None, _) => self.place_portal_ticket(pos.floor().as_ivec3()),
        }
        // `teleportCrossDimension`: `resetEmptyTime` in the new level.
        self.empty_time.reset();
        Some(true)
    }

    /// The ground a traveller by `route` waits for: the cell it is bound
    /// for and how far round it must have loaded.
    pub(super) fn trip_ground(&self, route: &Route) -> (IVec3, i32) {
        match *route {
            Route::Nether(trip) => (trip.target, 16),
            Route::NetherAt(at, _) => (at, 2),
            Route::EndSpawn { .. } => (crate::world::end::SPAWN, 2),
            Route::WorldSpawn { .. } => (self.world_spawn, 0),
            Route::At { pos, gateway, .. } => (pos.floor().as_ivec3(), gateway.radius()),
        }
    }

    /// Where a traveller of `size` and `yaw` by `route` comes out, its
    /// ground loaded: the position, motion and turn of its yaw, and the
    /// exit portal the search found (where its `PORTAL` ticket goes,
    /// `PLACE_PORTAL_TICKET`). `None`, with `route` now naming it
    /// ([`Route::NetherAt`]), when that portal lies outside the loaded area.
    pub(super) fn route_exit(
        &mut self,
        route: &mut Route,
        size: (f64, f64),
        yaw: f32,
    ) -> Option<(DVec3, DVec3, f32, Option<IVec3>)> {
        let mut ticket_at: Option<IVec3> = None;
        let (pos, vel, turn) = match *route {
            Route::Nether(trip) | Route::NetherAt(_, trip) => {
                let exit = match *route {
                    Route::NetherAt(at, _) => {
                        ticket_at = Some(at);
                        Some(self.world.portal_rect(at))
                    }
                    _ => {
                        let radius = if self.dimension == Dimension::Nether {
                            crate::world::portal::NETHER_PORTAL_RADIUS
                        } else {
                            crate::world::portal::OVERWORLD_PORTAL_RADIUS
                        };
                        match self.world.find_portal(trip.target, radius) {
                            Some(at) if !self.world.column_loaded(at.x, at.z) => {
                                *route = Route::NetherAt(at, trip);
                                return None;
                            }
                            Some(at) => {
                                ticket_at = Some(at);
                                Some(self.world.portal_rect(at))
                            }
                            // `getExitPortal` builds a spectator none.
                            None if trip.spectator => None,
                            None => self.world.create_portal(trip.target, trip.along_x).map(|r| (r, trip.along_x)),
                        }
                    }
                };
                self.nether_exit(exit, &trip, size, yaw)
            }
            Route::EndSpawn { vel } => {
                self.build_end_platform();
                (end_spawn_arrival(), vel, std::f32::consts::PI - yaw)
            }
            Route::WorldSpawn { vel } => (self.spawn_top(), vel, 0.0),
            Route::At { pos, vel, gateway: GatewayKind::Exact } => (pos, vel, 0.0),
            Route::At { pos, vel, gateway } => (self.finish_gateway(pos.floor().as_ivec3(), gateway), vel, 0.0),
        };
        Some((pos, vel, turn, ticket_at))
    }

    /// `createDimensionTransition` out of `exit` (the exit portal's
    /// rectangle and axis): the same place in it, free of collisions, the
    /// yaw and motion turned a quarter if the portals' axes differ. Returns
    /// the position, motion and the yaw's turn.
    pub(super) fn nether_exit(
        &self,
        exit: Option<(crate::world::portal::PortalRect, bool)>,
        trip: &PortalTrip,
        (width, height): (f64, f64),
        yaw: f32,
    ) -> (DVec3, DVec3, f32) {
        match exit {
            Some((rect, along_x)) => {
                let at = crate::world::portal::exit_position(rect, along_x, trip.offset, width, height);
                let (vel, turn) = if along_x != trip.along_x {
                    let java_yaw = crate::knockback::java_yaw_degrees(yaw);
                    (crate::world::portal::quarter_turn_motion(trip.vel, java_yaw), std::f32::consts::FRAC_PI_2)
                } else {
                    (trip.vel, 0.0)
                };
                (self.world.collision_free_position(at, width, height), vel, turn)
            }
            None => {
                log::error!("unable to create a portal at {}", trip.target);
                (trip.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), trip.vel, 0.0)
            }
        }
    }

    /// `Entity.adjustSpawnLocation`: the world spawn's column, one above
    /// the highest `MOTION_BLOCKING_NO_LEAVES` block, at its centre.
    pub(super) fn spawn_top(&mut self) -> DVec3 {
        let s = self.adjusted_world_spawn();
        let y = self.world.heightmap(crate::world::heightmap::Heightmap::MotionBlockingNoLeaves, s.x, s.z);
        DVec3::new(f64::from(s.x) + 0.5, f64::from(y), f64::from(s.z) + 0.5)
    }

    /// A traveller's batch arrives (`addDuringTeleport`): a falling block
    /// joins the world's (R8b), anything else the level's entities
    /// ([`crate::entity::Entities::arrive_via`]). Player seats are released.
    fn arrive_batch(&mut self, batch: &PortalBatch, pos: DVec3, vel: Option<DVec3>, travel: PortalMove) {
        let get = |key: &str| batch.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        if let Some(entry) = get(FALLING_KEY) {
            if let Some(f) = crate::world::falling::FallingBlock::parse(entry, get(FALLING_MOTION_KEY).unwrap_or("")) {
                let vel = vel.unwrap_or_else(|| f.motion());
                self.world.arrive_falling(f, pos, vel, crate::entity::portal_travel::ENTITY_PORTAL_COOLDOWN);
            }
            return;
        }
        self.mobs.entities.arrive_via(batch, pos, vel, travel, false);
    }

    /// `EndPlatformFeature.createEndPlatform(.., true)`: every block of the
    /// platform that isn't obsidian (its floor) or air (the three layers
    /// above) is replaced with `destroyBlock(pos, true)`, dropping what was
    /// there.
    pub(super) fn build_end_platform(&mut self) {
        let spawn = crate::world::end::SPAWN;
        for z in -2..=2 {
            for x in -2..=2 {
                for y in -1..3 {
                    let cell = spawn + IVec3::new(x, y, z);
                    let want = if y == -1 { Block::OBSIDIAN } else { Block::AIR };
                    let Some(was) = self.world.get_block(cell).filter(|&b| b != want) else { continue };
                    if was != Block::AIR {
                        self.world.spill_block(cell, was);
                        self.world.particles.push(crate::particles::Request::Break { cell, block: was });
                    }
                    self.world.set_block(cell, want);
                    // v1.0 R15b (AUT-01b): `destroyBlock`'s `block_destroy`.
                    if was != Block::AIR {
                        self.world.post_destroyed(cell, was);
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
    fn a_queued_gateway_keeps_a_live_rocket_but_saves_only_its_ordinary_properties() {
        use crate::entity::PlayerId;
        use voxelcraft::{content::fireworks::FIREWORK_ROCKET, inventory::Stack};
        let (mut game, dir) = crate::app::server::tests::open_test_server("gateway-rocket");
        let entry = IVec3::new(5, 75, 5);
        let exit = IVec3::new(1500, 75, 5);
        let at = entry.as_dvec3() + DVec3::splat(0.5);
        game.world.load_test_column(glam::IVec2::ZERO, 64);
        game.world.set_simulation_players_with_host(Some(at), [], [false]);
        game.world.set_block(entry, Block::END_GATEWAY);
        let entities = &mut game.mobs.entities;
        entities.gateways_mut().link(entry, exit);
        let id = PlayerId(7);
        entities.boost_firework(&Stack::new(FIREWORK_ROCKET, 1), id, at);
        entities.fireworks[0].life = 7;
        game.entity_portals();
        let [pending] = &game.portal_arrivals[..] else { panic!("expected queued rocket") };
        let live = pending.batch.clone();
        let text = arrivals_text(&game.portal_arrivals);
        let saved = parse_arrivals(&text).pop().unwrap().batch;
        assert_eq!(*live, *saved);
        for (batch, attached) in [(live, Some(id)), (saved, None)] {
            game.arrive_batch(&batch, exit.as_dvec3(), None, PortalMove::WithinLevel);
            let r = game.mobs.entities.fireworks.pop().unwrap();
            assert_eq!((r.attached, r.owner, r.life), (attached, Some(id), 7));
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn returning_entities_ignore_dry_leaves_but_land_above_water_in_them() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("return-height");
        game.world_spawn = IVec3::new(8, 64, 8);
        game.world.load_ground_now(game.world_spawn, 0);
        for command in [
            "setblock 8 240 8 stone strict",
            "setblock 8 250 8 oak_leaves[waterlogged=true] strict",
            "setblock 8 260 8 oak_leaves strict",
            "setblock 8 270 8 snow[layers=8] strict",
        ] {
            game.run_console_command(command);
        }
        let mut route = Route::WorldSpawn { vel: DVec3::Z };
        let (at, vel, _, _) = game.route_exit(&mut route, (0.6, 1.8), 0.0).unwrap();
        assert_eq!(at, DVec3::new(8.5, 251.0, 8.5));
        assert_eq!(vel, DVec3::Z);
        game.run_console_command("setblock 8 250 8 oak_leaves[waterlogged=false] strict");
        assert_eq!(game.spawn_top(), DVec3::new(8.5, 241.0, 8.5));
        drop(game);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saved_gateway_routes_keep_old_landings_and_distinguish_first_trips_with_and_without_islands() {
        let saved = r#"[
            {"to":"end","route":"at","pos":[100.5,50,0.5],"batch":[]},
            {"to":"end","route":"at","pos":[-6.5,85,2.5],"linked_gateway":true,"batch":[]},
            {"to":"end","route":"at","pos":[-6.5,85,2.5],"gateway_entry":[12,75,-8],"batch":[]},
            {"to":"end","route":"at","pos":[-6.5,85,2.5],"gateway_entry":[12,75,-8],"gateway_island":[-3,75,4],"batch":[]}
        ]"#;
        let arrivals = parse_arrivals(saved);
        let entry = IVec3::new(12, 75, -8);
        let exit = IVec3::new(-7, 85, 2);
        let kinds = [
            GatewayKind::Exact,
            GatewayKind::Linked,
            GatewayKind::New { entry, island: None },
            GatewayKind::New { entry, island: Some(IVec3::new(-3, 75, 4)) },
        ];
        assert_eq!(arrivals.len(), kinds.len());
        for (i, kind) in kinds.into_iter().enumerate() {
            let target = if i == 0 { IVec3::new(100, 50, 0) } else { exit };
            assert_eq!(arrivals[i].route, Route::gateway(target, kind, DVec3::ZERO));
        }
        assert_eq!(parse_arrivals(&arrivals_text(&arrivals)), arrivals);
    }

    #[test]
    fn waiting_travellers_round_trip_the_root_level_file() {
        let trip = PortalTrip {
            target: IVec3::new(-12, 70, 300),
            along_x: false,
            offset: DVec3::new(0.25, 0.5, 0.5),
            vel: DVec3::new(0.1, -0.2, 0.0),
            spectator: false,
        };
        let batch = PortalBatch::from(vec![("nether_mobs".into(), "{\"mobs\":[]}".into())]);
        let arrivals = vec![
            PortalArrival {
                to: Dimension::Nether,
                route: Route::Nether(trip),
                width: 0.6,
                height: 1.95,
                yaw: 1.5,
                batch: batch.clone(),
            },
            PortalArrival {
                to: Dimension::Overworld,
                route: Route::NetherAt(IVec3::new(5, 64, 9), trip),
                width: 0.98,
                height: 0.7,
                yaw: 0.0,
                batch: batch.clone(),
            },
            PortalArrival {
                to: Dimension::End,
                route: Route::EndSpawn { vel: DVec3::X },
                width: 0.25,
                height: 0.25,
                yaw: 0.0,
                batch: batch.clone(),
            },
            PortalArrival {
                to: Dimension::Overworld,
                route: Route::WorldSpawn { vel: DVec3::ZERO },
                width: 0.5,
                height: 0.5,
                yaw: 0.0,
                batch,
            },
        ];
        assert_eq!(parse_arrivals(&arrivals_text(&arrivals)), arrivals);
        assert!(parse_arrivals("not json").is_empty());
    }
}
