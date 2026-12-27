//! Device-free LAN exercise server. Reuses real world streaming, player physics and actions.
//! The desktop host additionally supplies device hands, GUI containers and entity replication.
use super::{Connection, Input, Listener, Packet, handshake};
use crate::agent::{Agent, Command};
use crate::datapack::active;
use crate::entity::{Entities, PlayerId};
use crate::rules::{GameMode, GameRules};
use crate::simulation::{TICK_SECONDS, difficulty::Difficulty};
use crate::world::{
    World,
    chunk::{ChunkData, chunk_of},
    custom_dimension::{self, Registry},
    portal::PortalTrip,
    terrain::{Dimension, Generator},
};
use glam::{DVec3, IVec3};
use serde_json::json;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

struct Session {
    connection: Connection,
    profile: Option<String>,
    input: Input,
    dead: bool,
    connected: std::time::Instant,
    /// v1.10 Track 1: the level this client was last welcomed to; a player
    /// in another one is welcomed again (Java's `ClientboundRespawnPacket`)
    /// and streamed that level's chunks afresh.
    dimension: Dimension,
    sent: BTreeMap<(i32, i32, i32), Arc<ChunkData>>,
    /// R7c (GEN-06): the map images this client has, as last sent.
    maps: super::maps::Sent,
    /// v1.5 Track 5: the advancement revision this client last got, and
    /// whether it asked for its statistics, as the desktop host keeps them.
    advancements_sent: Option<u32>,
    statistics_wanted: bool,
    /// v1.11 Track 3: the status ping this connection is, if it is one.
    status: super::status::Exchange,
    /// v1.13 Track 11: its handshake, until its mods are known.
    gate: super::mods::Gate,
}
pub struct HeadlessHost {
    listener: Listener,
    pub world: World,
    pub entities: Entities,
    pub players: BTreeMap<String, Agent>,
    sessions: Vec<Session>,
    spawn: DVec3,
    mode: GameMode,
    tick: u64,
    /// v1.5 Track 5: where players' progress is saved, and the profiles of
    /// those who have played here, online or not.
    saves: Option<std::path::PathBuf>,
    profiles: BTreeMap<String, serde_json::Value>,
    /// v1.8 Track 1: the installed packs' functions and loot data, for the
    /// advancement rewards its players earn, with the pack generation
    /// ([`active::versioned`]) they were read at.
    pack_data: Option<(u64, crate::commands::function::Functions, crate::loot_data::Registries)>,
    /// v1.8 Track 7: the waypoint manager, run as the desktop host runs
    /// it, and the `locator_bar` rule.
    waypoints: crate::waypoints::ServerWaypoints,
    pub locator_bar: bool,
    /// v1.8 Track 7: the guests' dialog custom actions, in order: the
    /// profile, the action's id and its payload's JSON.
    pub custom_clicks: Vec<(String, String, Option<String>)>,
    /// v1.10 Track 1: the levels other than the Overworld (`world`), each
    /// with its own world and entities, opened as players go there.
    levels: Vec<Level>,
    /// v1.10 Track 1: each player's level; the Overworld when absent.
    dimensions: BTreeMap<String, Dimension>,
    /// Captured once, as the desktop host keeps its world-start registry.
    registry: Registry,
    /// v1.10 Track 1: players on their way through a Nether portal, held
    /// at the trip's target in their new level until its ground has loaded.
    arriving: BTreeMap<String, PortalTrip>,
    /// v1.11 Track 3: what the status ping reports (Java's `motd`,
    /// `max-players` and `server-icon.png`).
    pub status: super::status::Info,
}

/// v1.11 Track 3: the harness's players (`Session`s that joined), and
/// connections beyond them that may be status pings.
pub const MAX_PLAYERS: usize = 8;
const STATUS_ROOM: usize = 4;

/// v1.10 Track 1: a level of the harness other than the Overworld.
struct Level {
    dimension: Dimension,
    world: World,
    entities: Entities,
}

/// The chunk radius the harness streams, in this game's chunks.
const VIEW: i32 = 4;

/// v1.5 Track 5: the file [`HeadlessHost::with_saves`] keeps players in: a
/// list of profiles with the desktop host's keys (`Agents::serialize`) for
/// what the harness runs.
pub const PLAYERS_FILE: &str = "players.json";

impl HeadlessHost {
    pub fn new(address: SocketAddr, world: World, spawn: DVec3, mode: GameMode) -> std::io::Result<Self> {
        let entities = Entities::new(world.generator.seed);
        let registry = Registry::from_text(&custom_dimension::active_text()).map_err(|e| super::bad(&e))?;
        Ok(Self {
            listener: Listener::bind(address)?,
            world,
            entities,
            players: BTreeMap::new(),
            sessions: Vec::new(),
            spawn,
            mode,
            tick: 0,
            saves: None,
            profiles: BTreeMap::new(),
            pack_data: None,
            waypoints: Default::default(),
            locator_bar: true,
            custom_clicks: Vec::new(),
            levels: Vec::new(),
            dimensions: BTreeMap::new(),
            registry,
            arriving: BTreeMap::new(),
            status: super::status::Info {
                motd: "A VoxelCraft Server".into(),
                max_players: MAX_PLAYERS,
                favicon: None,
                // v1.13 Track 11: what a guest needs, too.
                mods: super::mods::ModList::registered(),
            },
        })
    }

    /// v1.10 Track 1: the level `name` is in.
    pub fn dimension_of(&self, name: &str) -> Dimension {
        self.dimensions.get(name).copied().unwrap_or(Dimension::Overworld)
    }

    /// v1.10 Track 1: the world and entities of level `d`, opened if it
    /// isn't yet.
    fn level_mut(&mut self, d: Dimension) -> (&mut World, &mut Entities) {
        if d == Dimension::Overworld {
            return (&mut self.world, &mut self.entities);
        }
        let i = match self.levels.iter().position(|l| l.dimension == d) {
            Some(i) => i,
            None => {
                let generator = Arc::new(self.world.generator.sibling(d));
                let world = World::new_headless(generator, Default::default(), 2);
                let mut entities = Entities::new(world.generator.seed);
                entities.dimension = d;
                self.levels.push(Level { dimension: d, world, entities });
                self.levels.len() - 1
            }
        };
        let l = &mut self.levels[i];
        (&mut l.world, &mut l.entities)
    }

    /// v1.10 Track 1: the harness's `dimension <name>` command sends one
    /// player alone through a Nether portal's trip to `to`
    /// (`NetherPortalBlock.getPortalDestination`: the ratio of the two scales,
    /// at the player's height, clamped to the border). It arrives in the
    /// exit portal the search finds round the target, or one it builds, once
    /// that ground has loaded ([`HeadlessHost::arrive`]). The other players
    /// stay where they are.
    fn depart(&mut self, name: &str, to: Dimension) -> Result<(), String> {
        let from = self.dimension_of(name);
        if to == from || self.arriving.contains_key(name) {
            return Err(format!("already in the {}", to.name()));
        }
        let Some(mut agent) = self.players.remove(name) else { return Err("player is not in the game".into()) };
        let scale = from.coordinate_scale() / to.coordinate_scale();
        let p = agent.session.player.pos;
        let scaled = DVec3::new(p.x * scale, p.y, p.z * scale);
        let target = self.level_mut(to).0.border.clamp(scaled).floor().as_ivec3();
        agent.leave_level(self.level_mut(from).1);
        self.players.insert(name.to_owned(), agent);
        self.dimensions.insert(name.to_owned(), to);
        self.arriving.insert(name.to_owned(), PortalTrip::without_portal(target));
        Ok(())
    }

    /// v1.10 Track 1: travellers whose ground has loaded step out of the
    /// exit portal (found, or built along the X axis); the rest wait at
    /// their target, which keeps it streaming in.
    fn arrive(&mut self) {
        let waiting: Vec<(String, PortalTrip)> = self.arriving.iter().map(|(n, t)| (n.clone(), *t)).collect();
        for (name, trip) in waiting {
            let d = self.dimension_of(&name);
            let (world, _) = self.level_mut(d);
            let pos = if world.ground_loaded(trip.target, 16) {
                let radius = if d == Dimension::Nether {
                    crate::world::portal::NETHER_PORTAL_RADIUS
                } else {
                    crate::world::portal::OVERWORLD_PORTAL_RADIUS
                };
                let exit = match world.find_portal(trip.target, radius) {
                    Some(at) => Some(world.portal_rect(at)),
                    None => world.create_portal(trip.target, trip.along_x).map(|r| (r, trip.along_x)),
                };
                let pos = match exit {
                    Some((rect, along_x)) => {
                        let at = crate::world::portal::exit_position(rect, along_x, trip.offset, 0.6, 1.8);
                        world.collision_free_position(at, 0.6, 1.8)
                    }
                    None => trip.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5),
                };
                self.arriving.remove(&name);
                Some(pos)
            } else {
                None
            };
            if let Some(agent) = self.players.get_mut(&name) {
                let p = pos.unwrap_or(trip.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                agent.session.player.pos = p;
                agent.session.player.vel = DVec3::ZERO;
                agent.previous_pos = p;
                agent.session.vitals.arrive_at(p.y);
            }
        }
    }

    /// v1.5 Track 5: keeps players' advancements, statistics and positions
    /// in `dir`, as the desktop host keeps its guests' profiles: written
    /// when a player leaves and when the host closes or [saves](Self::save),
    /// and read back when they join again.
    pub fn with_saves(mut self, dir: std::path::PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        match std::fs::read_to_string(dir.join(PLAYERS_FILE)) {
            Ok(text) => {
                let profiles: Vec<serde_json::Value> =
                    serde_json::from_str(&text).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                for p in profiles {
                    if let Some(name) = p["name"].as_str() {
                        self.profiles.insert(name.to_owned(), p);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.saves = Some(dir);
        Ok(self)
    }

    /// Writes every player's profile, if this host saves.
    pub fn save(&mut self) -> std::io::Result<()> {
        for (name, agent) in &self.players {
            let d = self.dimensions.get(name).copied().unwrap_or_default();
            self.profiles.insert(name.clone(), profile(name, agent, d));
        }
        let Some(dir) = &self.saves else { return Ok(()) };
        let list: Vec<&serde_json::Value> = self.profiles.values().collect();
        let tmp = dir.join(format!("{PLAYERS_FILE}.tmp"));
        std::fs::write(&tmp, serde_json::to_string(&list)?)?;
        std::fs::rename(tmp, dir.join(PLAYERS_FILE))
    }

    /// Players whose connection went: `PlayerList.remove` counts
    /// `leave_game` and saves them.
    fn depart_missing(&mut self, sessions: &[Session]) {
        let gone: Vec<String> = self
            .players
            .keys()
            .filter(|name| !sessions.iter().any(|s| s.profile.as_ref() == Some(*name)))
            .cloned()
            .collect();
        for name in &gone {
            if let Some(mut agent) = self.players.remove(name) {
                agent.session.stats.award(crate::session::stats::Custom::LeaveGame);
                // v1.10 Track 1: a traveller leaving before it arrives is
                // saved at its target in its new level.
                if let Some(trip) = self.arriving.remove(name) {
                    agent.session.player.pos = trip.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                }
                let d = self.dimensions.remove(name).unwrap_or_default();
                // Harness IDs are per connection and can be reused by
                // another name. No profile here owns a persistent ride.
                agent.leave_level(self.level_mut(d).1);
                self.profiles.insert(name.clone(), profile(name, &agent, d));
            }
        }
        if !gone.is_empty()
            && let Err(e) = self.save()
        {
            log::warn!("LAN harness: players not saved: {e}");
        }
    }
    pub fn address(&self) -> SocketAddr {
        self.listener.address
    }
    /// One authority tick, always 50 ms of simulation regardless of I/O readiness.
    pub fn step(&mut self) -> std::io::Result<()> {
        self.resolve_books(None);
        for _ in 0..8 {
            let Some(mut connection) = self.listener.accept()? else { break };
            // v1.11 Track 3: room for status pings beside a full server.
            if self.sessions.len() >= MAX_PLAYERS + STATUS_ROOM {
                connection.close("Server full");
                continue;
            }
            self.sessions.push(Session {
                connection,
                profile: None,
                input: Input::default(),
                dead: false,
                connected: std::time::Instant::now(),
                dimension: Dimension::Overworld,
                sent: BTreeMap::new(),
                maps: Default::default(),
                advancements_sent: None,
                statistics_wanted: false,
                status: Default::default(),
                gate: Default::default(),
            });
        }
        let mut sessions = std::mem::take(&mut self.sessions);
        let mut joined = sessions.iter().filter(|s| s.profile.is_some()).count();
        sessions.retain_mut(|s| {
            if s.profile.is_none() && s.connected.elapsed() > std::time::Duration::from_secs(5) {
                s.connection.close("Handshake timed out");
                return false;
            }
            let Ok(packets) = s.connection.poll() else { return false };
            for packet in packets {
                if s.profile.is_none() {
                    // v1.11 Track 3: a status ping, never a player.
                    let status = || {
                        let players: Vec<String> = self.players.keys().cloned().collect();
                        self.status.status(&players, self.tick.wrapping_mul(0x9E37_79B9_7F4A_7C15))
                    };
                    match s.status.answer(&mut s.connection, &packet, status) {
                        super::status::Answer::Answered => continue,
                        super::status::Answer::Closed => return false,
                        super::status::Answer::Join => {}
                    }
                    // v1.13 Track 11: the version first, then the mods.
                    let packet = match s.gate.answer(&mut s.connection, packet, &self.status.mods) {
                        super::mods::Gated::Wait => continue,
                        super::mods::Gated::Join(hello) => hello,
                        super::mods::Gated::Refused { reason, line } => {
                            if let Some(line) = line {
                                log::info!("LAN harness: refused a guest over mods: {line}");
                            }
                            s.connection.close(&reason);
                            return false;
                        }
                    };
                    let name = match handshake(&packet) {
                        Ok(n) => n.to_owned(),
                        Err(e) => {
                            s.connection.close(&e);
                            return false;
                        }
                    };
                    if sessions_profile_taken(&self.players, &name) {
                        s.connection.close("Profile already connected");
                        return false;
                    }
                    if joined >= MAX_PLAYERS {
                        s.connection.close("Server full");
                        return false;
                    }
                    joined += 1;
                    let mut agent = Agent::new(self.spawn);
                    agent.bind_profile(&name);
                    agent.set_mode(self.mode);
                    // v1.10 Track 1: back in the level it left, as Java's
                    // `PlayerList.placeNewPlayer` reads `Dimension`.
                    let mut dimension = Dimension::Overworld;
                    if let Some(p) = self.profiles.get(&name) {
                        restore(&mut agent, p);
                        dimension = p[super::travel::DIMENSION_KEY]
                            .as_str()
                            .and_then(|name| super::dimensions::resolve(&self.registry, name))
                            .unwrap_or_default();
                    }
                    if dimension != Dimension::Overworld {
                        self.dimensions.insert(name.clone(), dimension);
                        self.level_mut(dimension);
                    }
                    s.dimension = dimension;
                    agent.id = PlayerId(self.players.values().map(|a| a.id.0).max().unwrap_or(0) + 1);
                    // A reused id starts with nothing tracked.
                    self.waypoints.forget(agent.id);
                    if self.mode.is_creative() {
                        agent.inventory.add(crate::item::Item::from(crate::world::block::Block::DIRT), 64);
                    }
                    let id = agent.id.0;
                    self.players.insert(name.clone(), agent);
                    s.profile = Some(name);
                    if s.connection.send_login(&self.registry, &self.world.generator, dimension, id).is_err() {
                        return false;
                    }
                    continue;
                }
                let name = s.profile.clone().unwrap();
                // v1.10 Track 1: the harness's own trip command.
                if let Packet::Command(text) = &packet
                    && let Some(to) = text.strip_prefix("dimension ")
                {
                    let result = super::dimensions::resolve(&self.registry, to.trim())
                        .ok_or_else(|| format!("no dimension {to}"))
                        .and_then(|to| self.depart(&name, to));
                    if let Err(e) = result {
                        let _ = s.connection.send(Packet::Chat(format!("Error: {e}")));
                    }
                    continue;
                }
                let name = name.as_str();
                let parsed = match packet {
                    Packet::Input(input) => {
                        s.input = input;
                        continue;
                    }
                    // v1.4 Track 1: the Statistics screen's request.
                    Packet::Command(text) if text == "statistics" => {
                        s.statistics_wanted = true;
                        continue;
                    }
                    Packet::Command(text) => Command::parse(&text),
                    // v1.5 Track 6 (DEF-04): the harness draws no players.
                    Packet::Skin { .. } => continue,
                    // The harness opens no GUI screens. Its block use is
                    // the agent's `place` and edits are checked below.
                    Packet::CommandBlock(_) | Packet::StructureBlock(_) | Packet::SignUpdate { .. } => continue,
                    // v1.8 Track 7: kept, as Java's server logs them.
                    Packet::CustomClick { id, payload } => {
                        self.custom_clicks.push((name.to_owned(), id, payload));
                        continue;
                    }
                    Packet::Book { pages, title, offhand } => Ok(Command::Book { pages, title, offhand }),
                    Packet::Disconnect(_) => {
                        s.connection.close("Player left");
                        return false;
                    }
                    _ => {
                        s.connection.close("Invalid harness packet");
                        return false;
                    }
                };
                let result = parsed.and_then(|command| {
                    if command.cheat() {
                        return Err("Headless harness cheats are disabled".into());
                    }
                    // v1.10 Track 1: in the player's own level.
                    let d = self.dimension_of(name);
                    let mut agent = self.players.remove(name).unwrap();
                    let entities = if d == Dimension::Overworld {
                        Some(&self.entities)
                    } else {
                        self.levels.iter().find(|l| l.dimension == d).map(|l| &l.entities)
                    };
                    let cover = entities.and_then(|e| {
                        if e.displays.is_empty() && !agent.session.holds_debug_stick(agent.selected) {
                            return None;
                        }
                        let others = self
                            .players
                            .iter()
                            .filter(|(n, _)| self.dimension_of(n) == d && !self.arriving.contains_key(*n))
                            .map(|(_, a)| &a.session);
                        e.interaction_cover(&agent.session, others)
                    });
                    // Maps belong to the save. A map made or scaled here
                    // shares both the image and id counter with every level.
                    let maps = std::mem::take(&mut self.world.maps);
                    let (world, entities) = self.level_mut(d);
                    world.maps = maps;
                    let result = match command {
                        // A remote edit requires the side granted by a
                        // prior use, even in the device-free harness.
                        Command::Sign(p, front, lines) => {
                            agent.session.edit_sign(world, p, front, lines).map_err(String::from)
                        }
                        _ => entities
                            .with_interaction_cover(cover, |entities| agent.execute(command, world, entities, &[])),
                    };
                    self.world.maps = std::mem::take(&mut world.maps);
                    let clicked = agent.session.has_sign_click();
                    let book = agent.book_use.take();
                    self.players.insert(name.to_owned(), agent);
                    if clicked {
                        self.run_sign_click(name, &mut s.connection);
                    }
                    if let Some(used) = book {
                        self.resolve_books(Some((name, d, used)));
                    }
                    result
                });
                if let Err(e) = result {
                    let _ = s.connection.send(Packet::Chat(format!("Error: {e}")));
                }
            }
            true
        });
        self.depart_missing(&sessions);
        for world in std::iter::once(&mut self.world).chain(self.levels.iter_mut().map(|l| &mut l.world)) {
            let dimension = world.generator.dimension;
            world.retain_sign_editors(|id, p| {
                self.players.iter().any(|(name, a)| {
                    a.id == id
                        && self.dimensions.get(name).copied().unwrap_or_default() == dimension
                        && !self.arriving.contains_key(name)
                        && a.session.can_keep_editing_sign(p)
                })
            });
        }
        // v1.10 Track 1: each level streams round its own players (Java's
        // `PLAYER_LOADING` tickets) and its travellers' targets.
        self.arrive();
        for world in std::iter::once(&mut self.world).chain(self.levels.iter_mut().map(|l| &mut l.world)) {
            let d = world.generator.dimension;
            let positions: Vec<_> = self
                .players
                .iter()
                .filter(|(n, _)| self.dimensions.get(*n).copied().unwrap_or_default() == d)
                .map(|(_, a)| a.player.pos)
                .collect();
            if d == Dimension::Overworld {
                world.update_players(self.spawn, &positions);
            } else if let Some(&first) = positions.first() {
                world.update_players(first, &positions);
            }
        }
        let mut maps = std::mem::take(&mut self.world.maps);
        for s in &mut sessions {
            let Some(name) = &s.profile else { continue };
            let d = self.dimensions.get(name).copied().unwrap_or_default();
            let travelling = self.arriving.contains_key(name);
            let (world, entities) = match d {
                Dimension::Overworld => (&mut self.world, &mut self.entities),
                _ => match self.levels.iter_mut().find(|l| l.dimension == d) {
                    Some(l) => (&mut l.world, &mut l.entities),
                    None => continue,
                },
            };
            let agent = self.players.get_mut(name).unwrap();
            // v1.10 Track 1: a player now in another level is welcomed to
            // it, and gets that level's chunks afresh.
            if s.dimension != d {
                s.dimension = d;
                s.sent.clear();
                if s.connection.send(Packet::welcome(&world.generator, d, agent.id.0)).is_err() {
                    s.dead = true;
                    continue;
                }
            }
            agent.player.yaw = s.input.yaw;
            agent.player.pitch = s.input.pitch.clamp(-1.55, 1.55);
            if s.input.sequence > 0 && !travelling {
                agent.selected = s.input.selected as usize;
                agent.hold(s.input.movement(), s.input.buttons & 8 != 0, s.input.buttons & 16 != 0);
            }
            if !travelling {
                // The same packet can change the held item, turn and
                // attack. Use the ray and slot that tick_mining will use.
                let cover = if !entities.displays.is_empty() || agent.session.holds_debug_stick(agent.selected) {
                    let viewer = &self.players[name].session;
                    let others = self
                        .players
                        .iter()
                        .filter(|(n, _)| {
                            self.dimensions.get(*n).copied().unwrap_or_default() == d && !self.arriving.contains_key(*n)
                        })
                        .map(|(_, a)| &a.session);
                    entities.interaction_cover(viewer, others)
                } else {
                    None
                };
                let agent = self.players.get_mut(name).unwrap();
                std::mem::swap(&mut world.maps, &mut maps);
                entities.with_interaction_cover(cover, |entities| {
                    agent.tick_rules(world, entities, Difficulty::Normal, &GameRules::default());
                });
                std::mem::swap(&mut world.maps, &mut maps);
            }
            let world = &*world;
            let agent = &self.players[name];
            let center = chunk_of(agent.player.pos.floor().as_ivec3());
            s.sent.retain(|p, _| (IVec3::new(p.0, p.1, p.2) - center).with_y(0).length_squared() <= 16);
            let chunks = world.network_chunks(center, VIEW);
            for (pos, data) in chunks {
                let key = (pos.x, pos.y, pos.z);
                if s.sent.get(&key).is_some_and(|old| Arc::ptr_eq(old, &data)) {
                    continue;
                }
                if s.connection.queued_bytes() > 512 * 1024 {
                    break;
                }
                if s.connection.send(Packet::Chunk { pos, data: data.clone() }).is_err() {
                    s.dead = true;
                    break;
                }
                s.sent.insert(key, data);
            }
            // R7c (GEN-06): the images of the maps the agent carries, as
            // the desktop host sends them (Java's map data packets).
            if !s.dead && s.connection.queued_bytes() <= 512 * 1024 {
                let inventory = &agent.session.inventory;
                let mut ids: Vec<u32> = inventory
                    .slots
                    .iter()
                    .chain([&inventory.offhand, &inventory.cursor])
                    .flatten()
                    .filter_map(|s| s.map_id)
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                s.maps.retain(|id| ids.binary_search(&id).is_ok());
                for id in ids {
                    if let Some(map) = maps.maps.get(&id)
                        && let Some(packet) = s.maps.update(id, map)
                    {
                        let _ = s.connection.send(Packet::Map(Box::new(packet)));
                    }
                }
            }
            let mut snapshot =
                json!({"tick":self.tick,"sequence":s.input.sequence,"harness":true,"state":agent.observe(world,0)});
            // v1.10 Track 1: the player's own level.
            snapshot["dimension"] = json!(d.name());
            // v1.5 Track 5: the player's own progress, as the desktop host
            // sends it (`ClientboundUpdateAdvancementsPacket` when it changed,
            // `ClientboundAwardStatsPacket` when asked).
            let revision = agent.session.advancements.revision;
            if s.advancements_sent != Some(revision) {
                snapshot["advancements"] = json!(agent.session.advancements.serialize());
                s.advancements_sent = Some(revision);
            }
            if std::mem::take(&mut s.statistics_wanted) {
                snapshot["statistics"] = json!(agent.session.stats.serialize());
            }
            if s.dead || s.connection.send(Packet::State(snapshot)).and_then(|()| s.connection.flush()).is_err() {
                s.dead = true;
                s.connection.close("Client is too slow or disconnected");
            }
        }
        self.world.maps = maps;
        self.give_advancement_rewards();
        // v1.10 Track 1: the rest is the Overworld's tick, with its own
        // players alone; the other levels' players stand aside meanwhile.
        let away: Vec<String> = self.dimensions.keys().cloned().collect();
        let away: Vec<(String, Agent)> =
            away.into_iter().filter_map(|n| self.players.remove(&n).map(|a| (n, a))).collect();
        for l in &mut self.levels {
            // Players and commands can complete builds in these levels
            // even though the harness only runs automation in the Overworld.
            crate::entity::golem::finish_golems(&mut l.world, &mut l.entities);
            l.entities.clear_pending_sounds();
            l.world.drops.clear();
            l.world.take_item_pops();
            l.world.primed_tnt.clear();
        }
        self.tick_waypoints(&mut sessions);
        crate::simulation::tick_world_rules(&mut self.world, self.spawn, true, 3);
        // `Block.pushEntitiesUp` for snow layers and farmland turned to dirt.
        let block_pushes = self.world.take_block_pushes();
        for &(cell, bottom, top) in &block_pushes {
            for agent in self.players.values_mut() {
                let shape = agent.session.player.collision_shape();
                crate::world::precipitation::push_entity_up(&mut agent.session.player.pos, shape, cell, bottom, top);
            }
        }
        self.entities.apply_block_pushes(&block_pushes);
        // v0.17 Track B: moving blocks push the harness players and entities.
        for agent in self.players.values_mut() {
            crate::world::piston::push_player(&self.world, &mut agent.session.player);
        }
        self.entities.apply_piston_pushes(&self.world);
        // The automation entity pass (hoppers, carts, deferred dispenses)
        // with the harness's own entities and its players as dispense
        // targets. It simulates no item or projectile entities: those lists
        // are set aside for the pass, so hoppers and carts collect no loose
        // items here, and what the pass spawns into them (with its sounds)
        // is discarded, as block drops are below. Carts and stands stay.
        let e = &mut self.entities;
        let kept = (
            std::mem::take(&mut e.items),
            std::mem::take(&mut e.thrown),
            std::mem::take(&mut e.potions),
            std::mem::take(&mut e.arrows),
            std::mem::take(&mut e.fireballs),
            std::mem::take(&mut e.fireworks),
        );
        {
            use crate::entity::dispensed::DispenseTarget;
            let mut players: Vec<DispenseTarget<'_>> = self
                .players
                .values_mut()
                .map(|agent| {
                    let s = &mut agent.session;
                    let shape = s.player.collision_shape();
                    DispenseTarget {
                        pos: s.player.pos,
                        half_width: shape.half_width,
                        height: shape.height,
                        can_equip: !s.vitals.is_dead() && s.mode != crate::rules::GameMode::Spectator,
                        armor: &mut s.inventory.armor,
                        offhand: &mut s.inventory.offhand,
                    }
                })
                .collect();
            self.world.tick_automation_entities_with(&mut self.entities, &mut players);
        }
        crate::entity::golem::finish_golems(&mut self.world, &mut self.entities);
        let e = &mut self.entities;
        (e.items, e.thrown, e.potions, e.arrows, e.fireballs, e.fireworks) = kept;
        e.clear_pending_sounds();
        // As `Game::tick` does: players in a stalactite's cell as it lands
        // are hit on their next tick, and anchors used outside the Nether
        // explode (`RespawnAnchorBlock.explode`, power 5).
        for agent in self.players.values_mut() {
            let (min, max) = agent.player.collision_shape().aabb(agent.player.pos);
            agent.session.stalactite = agent.session.stalactite.max(self.world.stalactite_damage(min, max));
        }
        // Falling blocks hurt mobs and players in their cell as they land.
        for (cause, hits) in self.world.landing_impacts() {
            self.entities.falling_block_hits(hits, cause);
            for agent in self.players.values_mut() {
                if matches!(agent.session.mode, crate::rules::GameMode::Creative | crate::rules::GameMode::Spectator) {
                    continue;
                }
                let (min, max) = agent.player.collision_shape().aabb(agent.player.pos);
                let damage = hits
                    .iter()
                    .filter(|(p, _)| p.as_dvec3().cmplt(max).all() && (p.as_dvec3() + DVec3::ONE).cmpgt(min).all())
                    .map(|&(_, d)| d)
                    .fold(0.0, f32::max);
                if damage > 0.0 {
                    agent.hurt(damage, cause, DVec3::ZERO, &mut self.entities);
                }
            }
        }
        for cell in self.world.take_anchor_blasts() {
            let center = cell.as_dvec3() + DVec3::splat(0.5);
            let cells = self.world.exploded_cells(center, 5.0);
            self.entities.explode(&self.world, center, 5.0);
            for agent in self.players.values_mut() {
                if let Some((damage, push)) = agent.session.blast(&self.world, center, 5.0) {
                    agent.hurt_blast(
                        damage,
                        crate::simulation::damage::Cause::BAD_RESPAWN_POINT,
                        "explosion",
                        center,
                        push,
                        &mut self.entities,
                    );
                }
            }
            self.world.detonate_sourceless(&cells, 5.0, true, true, true);
        }
        // This harness simulates no item or TNT entities: what blocks drop
        // and TNT a blast primes are discarded rather than kept forever.
        self.world.drops.clear();
        self.world.take_item_pops();
        self.world.primed_tnt.clear();
        // v0.16 Track E: silverfish out of broken infested blocks.
        self.entities.release_silverfish(&mut self.world.released_silverfish);
        self.players.extend(away);
        sessions.retain(|s| !s.dead);
        self.depart_missing(&sessions);
        self.sessions = sessions;
        self.tick += 1;
        Ok(())
    }

    /// Signs, books and advancement rewards share one view of the players,
    /// their levels and the pack generation that supplied the command data.
    fn with_command_server<T>(
        &mut self,
        dimension: Dimension,
        f: impl FnOnce(&mut crate::commands::Server<'_>, Option<&active::Active>) -> T,
    ) -> T {
        use crate::commands::{LevelRef, PlayerRef, Server};
        let packs = self.prepare_command_packs();
        let places = self.players.keys().map(|n| (self.dimension_of(n), !self.arriving.contains_key(n))).collect();
        let players = self
            .players
            .iter_mut()
            .map(|(n, a)| PlayerRef { name: n.clone(), selected: a.selected, session: &mut a.session })
            .collect();
        let levels = std::iter::once(LevelRef {
            dimension: Dimension::Overworld,
            world: &mut self.world,
            entities: &mut self.entities,
        })
        .chain(self.levels.iter_mut().map(|l| LevelRef {
            dimension: l.dimension,
            world: &mut l.world,
            entities: &mut l.entities,
        }))
        .collect();
        let rules = GameRules::default();
        let mut server = Server::new(players, dimension, levels, &rules, self.tick);
        server.no_host = true;
        server.player_levels = places;
        if let Some((_, functions, registries)) = self.pack_data.as_mut() {
            server.functions = Some(functions);
            server.loot.registries = Some(registries);
        }
        f(&mut server, packs.as_deref())
    }

    /// This harness has no desktop console. A sign reached by a normal
    /// `place` still needs to run as the guest who clicked it.
    fn run_sign_click(&mut self, name: &str, connection: &mut Connection) {
        use crate::commands::Output;
        let Some(index) = self.players.keys().position(|n| n == name) else { return };
        let (id, outputs) = self.with_command_server(self.dimension_of(name), |server, _| {
            server.run_sign_click(index);
            (server.players[index].session.id, std::mem::take(&mut server.outputs))
        });
        for output in outputs {
            match output {
                Output::SignCustom(name, key, payload) => {
                    self.custom_clicks.push((name, key, payload.map(|v| v.to_string())));
                }
                Output::Dialog(to, shown) if to == id => {
                    let _ = connection.send(Packet::Dialog(shown.map(|d| d.to_lan().to_string())));
                }
                _ => {}
            }
        }
    }

    /// There is no book screen, but items and lecterns still change on
    /// use. Players on the device-free server have no cheats.
    fn resolve_books(&mut self, action: Option<(&str, Dimension, crate::session::interact::Used)>) {
        use crate::session::interact::Used;
        let mut loaded = Vec::new();
        for (dimension, world) in std::iter::once((Dimension::Overworld, &mut self.world))
            .chain(self.levels.iter_mut().map(|l| (l.dimension, &mut l.world)))
        {
            loaded.extend(world.take_loaded_books().into_iter().map(|pos| (dimension, pos)));
        }
        if loaded.is_empty() && action.is_none() {
            return;
        }
        let dimension = action.map_or(Dimension::Overworld, |(_, d, _)| d);
        self.with_command_server(dimension, |server, _| {
            for (level, pos) in loaded {
                server.resolve_lectern_book(level, pos);
            }
            let Some((name, _, used)) = action else { return };
            let Some(player) = server.players.iter().position(|p| p.name == name) else { return };
            match used {
                Used::OpenBook { slot } => server.resolve_held_book(player, crate::agent::PermissionLevel::All, slot),
                Used::LecternBook { cell } | Used::Lectern { cell } => server.resolve_lectern_book(dimension, cell),
                _ => {}
            }
        });
    }

    /// v1.8 Track 1: the loot and function rewards ([`crate::advancement::
    /// Rewards::needs_server`]) of the advancements its players completed,
    /// as the desktop host gives them (`AdvancementRewards.grant`): each
    /// player's loot rolled and given, the rest dropped for it alone, and
    /// the function run as it, with the installed packs' functions and
    /// loot tables.
    pub fn give_advancement_rewards(&mut self) {
        let due: Vec<_> = self
            .players
            .values_mut()
            .enumerate()
            .flat_map(|(i, a)| a.session.advancements.take_deferred_keys().into_iter().map(move |key| (i, key)))
            .collect();
        if due.is_empty() {
            // An idle host might never pay another reward after a reload.
            if self.pack_data.as_ref().is_some_and(|(g, ..)| active::changed_since(*g)) {
                self.pack_data = None;
            }
            return;
        }
        self.with_command_server(Dimension::Overworld, |server, packs| {
            let tree = crate::advancement::tree_in(packs);
            for (i, key) in due {
                if let Some(id) = tree.by_key(&key) {
                    server.advancement_rewards(i, &tree[usize::from(id.0)].rewards);
                }
            }
        });
        // The harness plays no sounds and shows no chat: the outputs go.
    }

    /// Keep the same generation alive for the command and its rewards.
    fn prepare_command_packs(&mut self) -> Option<std::sync::Arc<active::Active>> {
        let (generation, packs) = active::versioned();
        if self.pack_data.as_ref().is_none_or(|(g, ..)| *g != generation) {
            let (functions, registries) = match &packs {
                Some(a) => (
                    crate::commands::function::Functions::new(
                        crate::commands::function::FunctionLibrary::from_packs(&a.packs),
                        Default::default(),
                    ),
                    crate::loot_data::Registries::from_packs(&a.packs),
                ),
                None => Default::default(),
            };
            self.pack_data = Some((generation, functions, registries));
        }
        packs
    }

    /// v1.8 Track 7: the waypoint manager's tick, as the desktop host's:
    /// every player a receiver, and every player or mob with a transmit
    /// range a waypoint, the changes sent to each guest.
    fn tick_waypoints(&mut self, sessions: &mut [Session]) {
        use crate::waypoints::{self, Receiver, Transmitter};
        let spectator = |s: &crate::session::PlayerSession| s.mode == GameMode::Spectator;
        let receivers: Vec<Receiver> = self
            .players
            .values()
            .map(|a| Receiver {
                id: a.id,
                pos: a.session.player.pos,
                spectator: spectator(&a.session),
                range: waypoints::player_receive_range(&a.session),
                view_distance: VIEW * crate::world::chunk::CHUNK_SIZE_I / 16,
            })
            .collect();
        let mut transmitters: Vec<Transmitter> = self
            .players
            .iter()
            .map(|(name, a)| Transmitter {
                uuid: waypoints::player_uuid(name),
                player: Some(a.id),
                pos: a.session.player.pos,
                spectator: spectator(&a.session),
                range: waypoints::player_transmit_range(&a.session),
                icon: a.session.waypoint_icon.assigned(None),
                riders: Vec::new(),
            })
            .collect();
        transmitters.extend(self.entities.mobs.iter().filter(|m| m.alive() && m.uuid.is_some()).map(|m| Transmitter {
            uuid: m.uuid,
            player: None,
            pos: m.pos,
            spectator: false,
            range: waypoints::mob_transmit_range(m),
            icon: m.waypoint_icon.as_deref().cloned().unwrap_or_default().assigned(None),
            riders: Vec::new(),
        }));
        for (id, packet) in self.waypoints.update(self.locator_bar, &receivers, &transmitters) {
            let to = sessions
                .iter_mut()
                .find(|s| s.profile.as_ref().and_then(|n| self.players.get(n)).map(|a| a.id) == Some(id));
            if let Some(s) = to
                && s.connection.send(Packet::Waypoint(packet)).is_err()
            {
                s.dead = true;
            }
        }
    }

    /// v1.8 Track 7: `/dialog show` (or, `None`, `/dialog clear`) for one
    /// guest, sent as the desktop host sends it. Returns whether it went.
    pub fn show_dialog(&mut self, profile: &str, shown: Option<&crate::commands::dialog::Shown>) -> bool {
        let Some(s) = self.sessions.iter_mut().find(|s| s.profile.as_deref() == Some(profile)) else { return false };
        let json = shown.map(|d| d.to_lan().to_string());
        s.connection.send(Packet::Dialog(json)).and_then(|()| s.connection.flush()).is_ok()
    }

    /// Disconnects everyone, who leave as players do (and are saved).
    pub fn close(&mut self) {
        for s in &mut self.sessions {
            s.connection.close("Server closed");
        }
        self.sessions.clear();
        self.depart_missing(&[]);
        self.pack_data = None;
    }
}

#[test]
fn the_harness_adds_each_built_golem_once_in_its_own_level() {
    use crate::entity::MobKind;
    use crate::world::block::Block;

    let world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    let at = IVec3::new(8, 72, 8);
    let mut host = HeadlessHost::new("127.0.0.1:0".parse().unwrap(), world, at.as_dvec3(), GameMode::Survival).unwrap();
    let builds = [(Dimension::Overworld, at), (Dimension::Nether, at + IVec3::X)];
    for (d, head) in builds {
        let (w, _) = host.level_mut(d);
        w.insert_chunk(chunk_of(head), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w.set_block(head - IVec3::Y, Block::SNOW);
        w.set_block(head - IVec3::Y * 2, Block::SNOW);
        assert!(w.set_block_by_command(head, Block::CARVED_PUMPKIN));
    }
    host.step().unwrap();
    host.step().unwrap();
    for (d, head) in builds {
        let (_, e) = host.level_mut(d);
        assert_eq!(e.mobs.len(), 1);
        assert_eq!(e.mobs[0].kind, MobKind::SnowGolem);
        assert_eq!(e.mobs[0].pos.floor().as_ivec3(), head - IVec3::Y * 2);
    }
}

#[test]
fn an_idle_host_releases_obsolete_reward_data_before_another_reward() {
    let world = World::new_remote(Arc::new(Generator::new(7)), 2);
    let mut host = HeadlessHost::new("127.0.0.1:0".parse().unwrap(), world, DVec3::ZERO, GameMode::Survival).unwrap();
    let functions = crate::commands::function::Functions::default();
    let library = Arc::downgrade(&functions.library);
    // Simulate a previous install without changing the other tests' packs.
    host.pack_data = Some((u64::MAX, functions, Default::default()));
    host.give_advancement_rewards();
    assert!(library.upgrade().is_none());
    assert!(host.pack_data.is_none());
}

/// A player's profile as the desktop host saves it, for what the harness runs.
/// v1.10 Track 1: with the player's level.
fn profile(name: &str, agent: &Agent, dimension: Dimension) -> serde_json::Value {
    json!({
        "name": name,
        "position": agent.session.player.pos.to_array(),
        "stats": agent.session.stats.serialize(),
        "advancements": agent.session.advancements.serialize(),
        super::travel::DIMENSION_KEY: dimension.name(),
    })
}

/// Restores what [`profile`] saved.
fn restore(agent: &mut Agent, p: &serde_json::Value) {
    let pos = p["position"].as_array().filter(|v| v.len() == 3).and_then(|v| {
        let pos = DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?);
        (pos.is_finite() && pos.abs().max_element() <= 30_000_000.0).then_some(pos)
    });
    if let Some(pos) = pos {
        agent.session.player.pos = pos;
        agent.previous_pos = pos;
    }
    if let Some(text) = p["stats"].as_str() {
        agent.session.stats = crate::session::stats::Stats::parse(text);
    }
    if let Some(text) = p["advancements"].as_str() {
        agent.session.advancements = crate::advancement::Progress::deserialize(text);
    }
}
fn sessions_profile_taken(players: &BTreeMap<String, Agent>, name: &str) -> bool {
    players.contains_key(name)
}
impl Drop for HeadlessHost {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn generated_host(address: SocketAddr, seed: u64) -> std::io::Result<HeadlessHost> {
    generated_host_with(address, seed, Default::default())
}

/// v1.14 Track 0: [`generated_host`] for a world of these options.
pub fn generated_host_with(
    address: SocketAddr,
    seed: u64,
    options: Arc<crate::world::world_type::WorldOptions>,
) -> std::io::Result<HeadlessHost> {
    let generator = Arc::new(Generator::with_options(
        seed,
        Dimension::Overworld,
        crate::world::terrain::Generation::LATEST,
        options,
    ));
    let y = generator.column(0, 0).height as f64 + 1.0;
    let world = World::new_headless(generator, Default::default(), 2);
    HeadlessHost::new(address, world, DVec3::new(0.5, y, 0.5), GameMode::Survival)
}
/// No clocks/devices are involved in simulation; callers pace `step` at this interval.
pub const STEP: std::time::Duration = std::time::Duration::from_millis((TICK_SECONDS * 1000.0) as u64);
