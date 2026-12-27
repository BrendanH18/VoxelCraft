//! v1.8 Track 7: the locator bar's game side. The host runs Java's
//! `ServerWaypointManager` ([`ServerWaypoints`]) once a tick for each
//! occupied level and sends each player what changed:
//! the host's own screen and a split-screen player's apply it here, and a
//! LAN guest gets it as a waypoint packet (LAN tag 29) and applies it to
//! its own screen's [`ClientWaypoints`], as Java's client does with
//! `ClientboundTrackedWaypointPacket`.
//!
//! The bar is drawn from the screen's waypoints in the experience bar's
//! place ([`Game::locator_bar_ui`]), as `Hud.nextContextualInfoState`
//! chooses.

use std::collections::BTreeMap;

use glam::{DVec3, IVec3};
use voxelcraft::camera::CameraMode;
use voxelcraft::entity::PlayerId;
use voxelcraft::entity::holder::Uuid;
use voxelcraft::knockback::{java_yaw_degrees, wrap_degrees};
use voxelcraft::session::PlayerSession;
use voxelcraft::waypoints::{
    self, Camera, ClientWaypoints, Contextual, ExperienceDisplay, Pitch, Receiver, ServerWaypoints, Transmitter,
};

use super::Game;
use super::agents::Bot;
use super::view::View;
use crate::render::ui::Ui;
use crate::world::terrain::Dimension;

/// The waypoints of the players on this computer and the level managers.
#[derive(Default)]
pub(super) struct Locator {
    /// Connections belong to one level. Two levels can have players at
    /// identical coordinates, or receive the same traveller in turn.
    servers: Vec<(Dimension, ServerWaypoints)>,
    /// This screen's waypoints: the host's own, or a guest's from its host.
    pub here: ClientWaypoints,
    /// Split-screen players' own, by name.
    pub seats: BTreeMap<String, ClientWaypoints>,
    /// `LocalPlayer.experienceDisplayStartTick` of this screen's player
    /// and of each split-screen player.
    pub xp: ExperienceDisplay,
    pub seat_xp: BTreeMap<String, ExperienceDisplay>,
    /// Gives mobs without a UUID one (Java's entities always have one).
    seed: u64,
}

/// What a screen's bar needs beyond the waypoints.
pub(super) struct BarView<'a> {
    pub waypoints: &'a ClientWaypoints,
    pub xp: ExperienceDisplay,
    pub camera: Camera,
    /// Whose view it is, by UUID (never drawn), and the feet.
    pub own: Uuid,
    pub feet: DVec3,
    /// The player charges a jump on a jumpable vehicle, or its jump cools
    /// down (`willPrioritizeJumpInfo`).
    pub jumping: bool,
}

/// Java's chunks are 16 blocks; a view distance in this game's chunks is
/// twice that many of Java's.
fn java_view(chunks: i32) -> i32 {
    chunks * voxelcraft::world::chunk::CHUNK_SIZE_I / 16
}

impl Game {
    /// A team's colour for a score holder, as the waypoint icon takes it.
    fn waypoint_team(&self, holder: &str) -> Option<voxelcraft::scoreboard::TeamColor> {
        self.scoreboard.team_of(holder).and_then(|t| t.color)
    }

    /// One server tick for the local screens and connected guests. Every
    /// player or mob whose transmit range is above zero is a waypoint.
    pub(super) fn tick_waypoints(&mut self) {
        if self.lan.client.is_some() {
            return;
        }
        let mut previous = std::mem::take(&mut self.locator.servers);
        let mut packets = Vec::new();
        self.for_occupied_levels(|game| {
            let mut server = previous
                .iter()
                .position(|(d, _)| *d == game.dimension)
                .map(|i| previous.swap_remove(i).1)
                .unwrap_or_default();
            packets.extend(game.level_waypoints(&mut server));
            game.locator.servers.push((game.dimension, server));
        });
        for (_, mut server) in previous {
            packets.extend(server.update(false, &[], &[]));
        }
        // A player and a waypoint can travel together. Break the old
        // link before opening the new one, regardless of level order.
        for removing in [true, false] {
            for (id, packet) in &packets {
                if (packet.op == waypoints::Op::Untrack) == removing {
                    self.deliver_waypoint(*id, packet);
                }
            }
        }
    }

    fn level_waypoints(&mut self, server: &mut ServerWaypoints) -> Vec<(PlayerId, waypoints::Packet)> {
        let enabled = self.gamerules.bool("locator_bar");
        let host_view = self.world.render_distance();
        let mut receivers = Vec::new();
        let mut transmitters = Vec::new();
        let mut players: Vec<(PlayerId, &str, &voxelcraft::session::PlayerSession)> = Vec::new();
        // v1.11 Track 0: a dedicated server's absent host neither sees nor
        // shows a waypoint.
        if self.host_present() {
            players.push((voxelcraft::entity::PlayerId::HOST, self.lan.profile.as_str(), &self.session));
        }
        for (name, bot) in self.agents.players.iter().filter(|(_, b)| b.active) {
            players.push((bot.id, name.as_str(), &bot.agent.session));
        }
        for &(id, name, s) in &players {
            let spectator = s.mode == voxelcraft::rules::GameMode::Spectator;
            let guest = self.lan.peers.iter().find(|p| p.profile_name() == Some(name));
            let followed = self.split.follow.iter().any(|n| n == name);
            if followed && !self.locator.seats.contains_key(name) {
                // A guest can already be tracking stationary waypoints
                // when their first local view opens. Give the new screen
                // the initial tracks, even if nothing has moved.
                server.forget(id);
                self.locator.seats.entry(name.to_owned()).or_default();
            }
            if id == PlayerId::HOST || guest.is_some() || followed {
                let distance = guest.map_or(host_view, |p| p.view().min(self.settings.render_distance));
                receivers.push(Receiver {
                    id,
                    pos: s.player.pos,
                    spectator,
                    range: waypoints::player_receive_range(s),
                    view_distance: java_view(distance),
                });
            }
            let range = waypoints::player_transmit_range(s);
            if range > 0.0 {
                transmitters.push(Transmitter {
                    uuid: waypoints::player_uuid(name),
                    player: Some(id),
                    pos: s.player.pos,
                    spectator,
                    range,
                    icon: s.waypoint_icon.assigned(self.waypoint_team(name)),
                    riders: Vec::new(),
                });
            }
        }
        // Mobs: a range only `/attribute` gives them.
        let mut missing = Vec::new();
        for (i, m) in self.mobs.entities.mobs.iter().enumerate() {
            if !m.alive() {
                continue;
            }
            let range = waypoints::mob_transmit_range(m);
            if range <= 0.0 {
                continue;
            }
            if !m.uuid.is_some() {
                missing.push(i);
                continue;
            }
            let riders = players
                .iter()
                .filter(|(_, _, s)| s.player.vehicle == Some(m.uid | voxelcraft::entity::mounts::MOB_VEHICLE))
                .map(|&(id, _, _)| id)
                .collect();
            let icon = m.waypoint_icon.as_deref().cloned().unwrap_or_default();
            transmitters.push(Transmitter {
                uuid: m.uuid,
                player: None,
                pos: m.pos,
                spectator: false,
                range,
                icon: icon.assigned(self.waypoint_team(&m.uuid.to_string())),
                riders,
            });
        }
        drop(players);
        for i in missing {
            self.locator.seed = self.locator.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let (high, low) = (self.locator.seed ^ self.command_seed, self.locator.seed.rotate_left(29) ^ 0x9E37);
            self.mobs.entities.mobs[i].uuid = Uuid::random(high, low);
        }
        server.update(enabled, &receivers, &transmitters)
    }

    fn deliver_waypoint(&mut self, id: PlayerId, packet: &waypoints::Packet) {
        if id == PlayerId::HOST {
            self.locator.here.apply(packet);
            return;
        }
        let Some((_, name)) = self.spot_of(id) else { return };
        let guest = self.lan.peers.iter().position(|p| p.profile_name() == Some(name));
        if self.split.follow.iter().any(|n| n == name) {
            self.locator.seats.entry(name.to_owned()).or_default().apply(packet);
        }
        if let Some(i) = guest {
            self.lan.peers[i].send_waypoint(packet);
        }
    }

    /// Once a client tick: `setExperienceValues`' display start for this
    /// screen's player and each split-screen player.
    pub(super) fn locator_client_tick(&mut self) {
        let tick = self.client_ticks as i64;
        self.locator.xp.observe(self.session.vitals.xp.progress(), tick);
        let seated: Vec<(String, f32)> =
            self.followed().map(|(name, b)| (name.clone(), b.agent.session.vitals.xp.progress())).collect();
        self.locator.seat_xp.retain(|name, _| seated.iter().any(|(n, _)| n == name));
        self.locator.seats.retain(|name, _| seated.iter().any(|(n, _)| n == name));
        for (name, progress) in seated {
            self.locator.seat_xp.entry(name).or_default().observe(progress, tick);
        }
    }

    /// The enchanting and anvil screens bring the experience bar back for
    /// a while as they open (`experienceDisplayStartTick = tickCount`).
    pub(super) fn show_experience_bar(&mut self, seat: Option<&str>) {
        let tick = self.client_ticks as i64;
        match seat {
            None => self.locator.xp.show(tick),
            Some(name) => self.locator.seat_xp.entry(name.to_string()).or_default().show(tick),
        }
    }

    /// A LAN guest's waypoint packet from its host.
    pub(super) fn receive_waypoint(&mut self, packet: &waypoints::Packet) {
        self.locator.here.apply(packet);
    }

    /// Java 26.4.1's `LocatorBar.extractRenderState` projects from the
    /// camera that drew the world, including interpolation and clipping.
    fn bar_camera(&self, view: &View, session: &PlayerSession, mode: CameraMode) -> Camera {
        let (pos, forward, fov) = match view.eye.get() {
            Some(eye) => (eye.camera, eye.forward, eye.fov),
            // A HUD built before its first frame uses the current tick.
            None => {
                let eye = session.player.eye() + DVec3::Y * session.player.camera_eye_offset(1.0);
                let (pos, forward) = self.camera_pose(session, mode, eye, self.view_look(session, 1.0));
                (pos, forward, view.drawn_fov.get().unwrap_or(self.settings.fov))
            }
        };
        // Recover the game's angle before converting to Java degrees. A
        // tiny positive yaw at due south floors a centred dot one pixel left.
        let yaw = wrap_degrees(java_yaw_degrees(forward.z.atan2(forward.x)));
        let pitch = (-forward.y).atan2(forward.x.hypot(forward.z)).to_degrees();
        Camera { pos, yaw, pitch, fov }
    }

    /// The bar's view for this screen's player.
    pub(super) fn host_bar_view(&self) -> BarView<'_> {
        let p = &self.session.player;
        BarView {
            waypoints: &self.locator.here,
            xp: self.locator.xp,
            camera: self.bar_camera(&self.view, &self.session, self.camera),
            own: self.camera_uuid(&self.lan.profile, &self.session),
            feet: p.pos,
            jumping: self.jump_charging(p.vehicle),
        }
    }

    /// A split-screen player's bar view, `None` without waypoints of its own.
    pub(super) fn seat_bar_view(&self, name: &str, bot: &Bot) -> Option<BarView<'_>> {
        let waypoints = self.locator.seats.get(name)?;
        let session = &bot.agent.session;
        let p = &session.player;
        Some(BarView {
            waypoints,
            xp: self.locator.seat_xp.get(name).copied().unwrap_or_default(),
            camera: self.bar_camera(&bot.view, session, bot.camera),
            own: self.camera_uuid(name, session),
            feet: p.pos,
            jumping: self.jump_charging(p.vehicle),
        })
    }

    /// v1.14 Track 9: who the bar has no dot for: the player whose view it
    /// is, or what they see through (`getCameraEntity`).
    fn camera_uuid(&self, name: &str, session: &voxelcraft::session::PlayerSession) -> Uuid {
        use voxelcraft::commands::riding::Camera as Seen;
        let own = || waypoints::player_uuid(name);
        match session.camera {
            None => own(),
            Some(Seen::Player(id)) if id == self.session.id => waypoints::player_uuid(&self.lan.profile),
            Some(Seen::Player(id)) => {
                let other = self.agents.players.iter().find(|(_, b)| b.id == id);
                other.map_or_else(own, |(name, _)| waypoints::player_uuid(name))
            }
            Some(camera) => match camera.key(&self.world, &self.mobs.entities) {
                Some(voxelcraft::entity::targets::Key::Mob(i)) => self.mobs.entities.mobs[i].uuid,
                _ => own(),
            },
        }
    }

    /// `getJumpRidingScale() > 0` or the vehicle's jump cooldown.
    fn jump_charging(&self, vehicle: Option<u32>) -> bool {
        vehicle
            .and_then(|id| self.mobs.entities.mount(id))
            .and_then(|m| m.mount.as_deref())
            .is_some_and(|s| s.jump_charge > 0.0 || s.jump_cooldown() > 0)
    }

    /// The entities this computer has, for a `Position` waypoint's point:
    /// a player's or mob's block and eye.
    fn waypoint_entity(&self, id: Uuid) -> Option<(IVec3, DVec3)> {
        let host = self.host_present().then_some((self.lan.profile.as_str(), &self.session.player));
        let mut players = host.into_iter().chain(
            self.agents.players.iter().filter(|(_, b)| b.active).map(|(n, b)| (n.as_str(), &b.agent.session.player)),
        );
        if let Some((_, p)) = players.find(|(name, _)| waypoints::player_uuid(name) == id) {
            return Some((p.pos.floor().as_ivec3(), p.eye()));
        }
        let m = self.mobs.entities.mobs.iter().find(|m| m.uuid == id && m.alive())?;
        Some((m.pos.floor().as_ivec3(), m.eye_position()))
    }

    /// `Hud.extractHotbarAndDecorations`' contextual bar: which of the
    /// experience bar, the locator bar and the vehicle's jump bar shows.
    pub(super) fn contextual_bar(view: &BarView, jumpable: bool, experience: bool, tick: i64) -> Contextual {
        waypoints::contextual(view.waypoints.has_waypoints(), jumpable, view.jumping, experience, view.xp.recent(tick))
    }

    /// `LocatorBar.extractBackground` and `extractRenderState`, with the
    /// bar's top at `top` (this game's HUD sits `top - java_top` from
    /// Java's).
    pub(super) fn locator_bar_ui(&self, ui: &mut Ui, view: &BarView, top: f32) {
        use voxelcraft::waypoints::art;
        let (sw, sh) = ui.size();
        let (gw, gh) = (sw.floor() as i32, sh.floor() as i32);
        let (left, java_top) = waypoints::bar_origin(gw, gh);
        let dy = top - java_top as f32;
        let left = ((sw - waypoints::BAR_W as f32) / 2.0).floor().max(left as f32);
        // The background: a nine-slice of the 12 × 5 sprite, 182 wide.
        let border = art::BACKGROUND_BORDER as f32;
        let (bw, bh) = (art::BACKGROUND_SIZE.0 as f32, art::BACKGROUND_SIZE.1 as f32);
        let part = |ui: &mut Ui, x: f32, w: f32, u0: f32, u1: f32| {
            sprite(ui, art::BACKGROUND, [x, top, w, bh], [u0, 0.0, u1, bh], WHITE_RGB);
        };
        part(ui, left, border, 0.0, border);
        part(ui, left + border, waypoints::BAR_W as f32 - 2.0 * border, border, bw - border);
        part(ui, left + waypoints::BAR_W as f32 - border, border, bw - border, bw);
        let installed = art::installed();
        let known = |id: Uuid| self.waypoint_entity(id);
        let dots =
            waypoints::layout(gw, gh, view.waypoints, &installed.styles, &view.camera, view.own, view.feet, &known);
        let frame = waypoints::arrow_frame(self.client_ticks);
        for d in dots {
            let layer = installed.sprites.layer(d.sprite.as_deref());
            let (x, y) = (d.x as f32, d.y as f32 + dy);
            let dot = waypoints::DOT as f32;
            sprite(ui, layer, [x, y, dot, dot], [0.0, 0.0, dot, dot], d.color);
            if let Some((pitch, ax, ay)) = d.arrow {
                let base = if pitch == Pitch::Up { art::ARROW_UP } else { art::ARROW_DOWN };
                let (aw, ah) = (waypoints::ARROW_W as f32, waypoints::ARROW_H as f32);
                sprite(ui, base + frame as u16, [ax as f32, ay as f32 + dy, aw, ah], [0.0, 0.0, aw, ah], WHITE_RGB);
            }
        }
    }
}

const WHITE_RGB: u32 = 0xFF_FFFF;

/// Part `[u0, v0, u1, v1]` (in the 16 × 16 layer's pixels) of a sprite
/// layer over `[x, y, w, h]`, tinted by an RGB colour.
fn sprite(ui: &mut Ui, layer: u16, [x, y, w, h]: [f32; 4], [u0, v0, u1, v1]: [f32; 4], rgb: u32) {
    let k = 1.0 / 16.0;
    let (u0, v0, u1, v1) = (u0 * k, v0 * k, u1 * k, v1 * k);
    let c = |shift: u32| f32::from(((rgb >> shift) & 255) as u8) / 255.0;
    ui.quad(
        [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
        f32::from(layer),
        [c(16), c(8), c(0), 1.0],
    );
}
