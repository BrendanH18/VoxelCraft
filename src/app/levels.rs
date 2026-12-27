//! v1.0 final F11: the dimensions the host isn't in, run as Java 26.3 runs
//! them ([verification record](../../docs/verification/2026-11-28-v1.0-final-f11-dimensions.md)).
//!
//! Each server tick visits the Overworld, Nether and End in order, then
//! open pack levels in registry order. A level with no players only loads
//! what its chunk tickets reach ([`voxelcraft::world::tickets`]). Portal
//! arrivals hold a ticket for 300 ticks, flying pearls hold their own.
//! Entities and block entities stop after 300 empty ticks.
//!
//! The host uses `self.world` and `self.mobs.entities`. Every other open
//! dimension is a [`Level`] with its own world, entities and players.
//! [`Game::with_level`] swaps one into those fields so the same game code
//! can handle commands, interactions and events. During that swap,
//! `self.unattended` means the host is elsewhere. Guests, controller
//! seats and agents in this level still act and hear its sounds. A host
//! trip swaps the destination in permanently ([`Game::switch_dimension`]).

use glam::{DVec3, IVec3};

use voxelcraft::world::tickets::{self, EmptyTime, TicketKind, Tickets};

use crate::world::World;
use crate::world::terrain::Dimension;

use super::Game;
use super::dimension;

/// The level file key for a level's persistent tickets
/// (`TicketStorage`'s `chunk_tickets`), written only when it has some.
pub(super) const TICKETS_KEY: &str = "chunk_tickets";

/// A dimension the host isn't in.
pub(super) struct Level {
    pub dimension: Dimension,
    pub world: World,
    pub entities: crate::entity::Entities,
    pub tickets: Tickets,
    pub empty: EmptyTime,
    /// This level's local and remote players, as in Java's
    /// `ServerLevel.players()`. Swapped into `self.agents.players` with it.
    pub players: std::collections::BTreeMap<String, super::agents::Bot>,
    /// v1.10 Track 1: what this level's guests hear and see since their
    /// last snapshot (the host's level keeps its own in `self.audio.tap`,
    /// `self.lan.effects` and `self.lan.horns`).
    pub tap: Option<Vec<crate::audio::Tapped>>,
    pub effects: Vec<(DVec3, serde_json::Value)>,
    pub horns: Vec<(crate::entity::PlayerId, DVec3)>,
    particles: crate::particles::System,
    sign_text: crate::render::signs::TextCache,
    table_books: crate::entity::model::TableBooks,
    weathering: crate::render::look::Weathering,
    sky_memory: std::cell::Cell<super::look::SkyMemory>,
    end_flash: super::split::LevelFlash,
}

impl Level {
    pub(super) fn new(
        dimension: Dimension,
        world: World,
        entities: crate::entity::Entities,
        tickets: Tickets,
        empty: EmptyTime,
    ) -> Self {
        Self {
            dimension,
            particles: crate::particles::System::new(world.generator.seed),
            sign_text: Default::default(),
            table_books: Default::default(),
            weathering: Default::default(),
            sky_memory: Default::default(),
            end_flash: Default::default(),
            world,
            entities,
            tickets,
            empty,
            players: Default::default(),
            tap: None,
            effects: Vec::new(),
            horns: Vec::new(),
        }
    }

    /// v1.10 Track 1: whether a player is playing in this level.
    pub(super) fn attended(&self) -> bool {
        self.players.values().any(|b| b.active)
    }

    /// Closing a level's last local view releases the renderer's copy of
    /// its terrain and stops client animations until someone looks again.
    pub(super) fn set_viewed(&mut self, viewed: bool) {
        if !viewed && !self.world.is_background() {
            self.particles.clear();
            self.sign_text = Default::default();
            self.table_books = Default::default();
            self.weathering = Default::default();
            self.sky_memory = Default::default();
            self.end_flash = Default::default();
        }
        self.world.set_background(!viewed);
    }
}

/// A command can open a dimension and use its loot tables before the
/// level has ever ticked. Carry the same clock and faded weather into it
/// that the other running levels see.
#[derive(Clone, Copy)]
struct LevelEnvironment {
    day_ticks: i64,
    raining: bool,
    rain: f32,
    thunder: f32,
}

impl LevelEnvironment {
    fn current(game: &Game) -> Self {
        Self {
            day_ticks: game.day_ticks(),
            raining: game.weather.is_raining(),
            rain: game.weather.rain_level(),
            thunder: game.weather.thunder_level(),
        }
    }

    fn apply(self, world: &mut World, entities: &mut crate::entity::Entities) {
        let weather = world.generator.dimension.can_have_weather();
        world.raining = weather && self.raining;
        world.rain_level = if weather { self.rain } else { 0.0 };
        world.thunder_level = if weather { self.thunder } else { 0.0 };
        world.loot_day_time = Some(self.day_ticks);
        entities.set_loot_level(world);
    }
}

impl Game {
    pub(super) fn update_level_environment(&mut self) {
        LevelEnvironment::current(self).apply(&mut self.world, &mut self.mobs.entities);
    }

    /// Immediate changes such as /time and /reload also reach the levels
    /// held aside during a guest's command. They may be frozen indefinitely.
    pub(super) fn update_all_level_environments(&mut self) {
        let environment = LevelEnvironment::current(self);
        environment.apply(&mut self.world, &mut self.mobs.entities);
        for level in self.levels.iter_mut().chain(&mut self.across.held) {
            environment.apply(&mut level.world, &mut level.entities);
        }
    }
}

/// Inputs needed to open another level without borrowing any player, or
/// the current world's mutable state. A command may need these while it
/// already holds both.
pub(super) struct Loader {
    environment: LevelEnvironment,
    source: crate::world::LevelSource,
    riders: Vec<(crate::entity::PlayerId, Dimension)>,
    mods: voxelcraft::mods::Mods,
    render_distance: i32,
    simulation_distance: i32,
    writable: bool,
}

impl Loader {
    pub(super) fn new(game: &Game) -> Self {
        Self {
            environment: LevelEnvironment::current(game),
            source: game.world.level_source(),
            riders: game.living_riders(),
            mods: game.mods.server.clone(),
            render_distance: game.settings.render_distance,
            simulation_distance: game.settings.simulation_distance,
            writable: game.writable_levels(),
        }
    }

    pub(super) fn open(
        &self,
        root: &crate::world::storage::Storage,
        overworld: &std::collections::BTreeMap<String, String>,
        offline: &std::collections::BTreeMap<String, serde_json::Value>,
        arrivals: &[super::portal_travel::PortalArrival],
        d: Dimension,
    ) -> (Level, Option<String>) {
        let (chunks, props, notice) = dimension::load_dimension(root, d, overworld);
        let mut world = self.source.open(d, chunks, self.render_distance);
        world.set_simulation_distance(self.simulation_distance);
        world.set_background(true);
        let regions = dimension::attach_regions(&mut world, root, d, &props, self.writable);
        let mut entities = crate::entity::Entities::new(world.generator.seed);
        // Loading a resident saved before its first tick can allocate an ID.
        super::portal_travel::reserve_arrival_ids(arrivals, d, &mut entities);
        let mut tickets = Tickets::default();
        dimension::restore_contents(&mut world, &mut entities, &mut tickets, &props, &self.mods);
        self.environment.apply(&mut world, &mut entities);
        dimension::reconcile_rides(&mut entities, d, &self.riders, offline, None);
        let level = Level::new(d, world, entities, tickets, EmptyTime::default());
        log::info!("the {} runs in the background", d.name());
        (level, notice.into_iter().chain(regions).reduce(|a, b| format!("{a} {b}")))
    }
}

/// `MinecraftServer.getAllLevels`' order: the Overworld, then the Nether,
/// then the End, followed by the packs' resource keys.
pub(super) fn order(d: Dimension) -> (u8, &'static str, &'static str) {
    d.level_order()
}

/// The dimensions to open as background levels, oldest need first: those
/// travellers are bound for, the Nether while it owes portals, and those
/// pearls of players in the game wait in; none already `live`.
pub(super) fn waiting_levels(
    arrivals: &[super::portal_travel::PortalArrival],
    owed_portals: bool,
    pearls: &[Dimension],
    live: &[Dimension],
) -> Vec<Dimension> {
    let mut out: Vec<Dimension> = Vec::new();
    let wanted =
        arrivals.iter().map(|a| a.to).chain(owed_portals.then_some(Dimension::Nether)).chain(pearls.iter().copied());
    for d in wanted {
        if !live.contains(&d) && !out.contains(&d) && Dimension::from_name(d.name()) == Some(d) {
            out.push(d);
        }
    }
    out
}

/// The Java chunk of a block position.
pub(super) fn chunk_at(p: IVec3) -> glam::IVec2 {
    tickets::chunk_of(p.x, p.z)
}

impl Game {
    pub(super) fn swap_presentation(&mut self, level: &mut Level) {
        std::mem::swap(&mut self.particles, &mut level.particles);
        std::mem::swap(&mut self.mobs.sign_text, &mut level.sign_text);
        std::mem::swap(&mut self.mobs.table_books, &mut level.table_books);
        std::mem::swap(&mut self.weathering, &mut level.weathering);
        std::mem::swap(&mut self.sky_memory, &mut level.sky_memory);
        std::mem::swap(&mut self.end_flash, &mut level.end_flash);
    }

    /// Swaps `level` with the host's: world, entities, dimension, tickets
    /// and empty time. The game-wide maps and loot sequences stay with
    /// `self.world`. Its own inverse.
    pub(super) fn swap_level(&mut self, level: &mut Level) {
        std::mem::swap(&mut self.world, &mut level.world);
        std::mem::swap(&mut self.mobs.entities, &mut level.entities);
        std::mem::swap(&mut self.dimension, &mut level.dimension);
        std::mem::swap(&mut self.tickets, &mut level.tickets);
        std::mem::swap(&mut self.empty_time, &mut level.empty);
        self.world.maps = std::mem::take(&mut level.world.maps);
        self.world.loot_sequences = std::mem::take(&mut level.world.loot_sequences);
        // v1.10 Track 1: its players, and what they hear and see.
        std::mem::swap(&mut self.agents.players, &mut level.players);
        std::mem::swap(&mut self.audio.tap, &mut level.tap);
        self.audio.set_level(self.dimension);
        std::mem::swap(&mut self.lan.effects, &mut level.effects);
        std::mem::swap(&mut self.lan.horns, &mut level.horns);
        self.swap_presentation(level);
        // R13: each level's entities know their dimension (portal tags).
        self.mobs.entities.dimension = self.dimension;
        level.entities.dimension = level.dimension;
    }

    /// Runs `f` with background level `i` swapped in as the current one,
    /// unattended: the host and the players in the host's level aren't
    /// there. The level's own players hear it through their LAN tap or
    /// local view. A level nobody is in plays nothing.
    pub(super) fn with_level<R>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut level = self.levels.remove(i);
        let attended = level.attended();
        let host = self.host_dimension.unwrap_or(self.dimension);
        self.swap_level(&mut level);
        let was = std::mem::replace(&mut self.unattended, true);
        let host_was = self.host_dimension.replace(host);
        let muted = self.audio.suppress(!attended);
        // v1.10 Track 1: the players held aside keep their IDs reserved,
        // and those of them in the game are still online.
        self.agents.reserve_away(level.players.values().map(|b| (b.id, b.active)));
        // v1.12 Track 1: the level held aside stays in reach, its players
        // still on the server's list ([`super::across_levels`]).
        self.across.held.push(level);
        let r = f(self);
        let mut level = self.across.held.pop().unwrap();
        self.audio.suppress(muted);
        self.host_dimension = host_was;
        self.unattended = was;
        self.swap_level(&mut level);
        self.levels.insert(i, level);
        if !was {
            // A data pack reload the level's commands asked for, now that
            // every level and player is back in place.
            self.apply_data_pack_reload();
            self.refresh_away_ids();
            for notice in std::mem::take(&mut self.across.load_notices) {
                self.report_load_damage(&notice);
            }
        }
        r
    }

    /// v1.10 Track 1: the level the host is in, whichever is swapped in.
    pub(super) fn host_dimension_now(&self) -> Dimension {
        self.host_dimension.unwrap_or(self.dimension)
    }

    /// The background level of `d`, if it is loaded.
    pub(super) fn level_index(&self, d: Dimension) -> Option<usize> {
        self.levels.iter().position(|l| l.dimension == d)
    }

    /// Whether the host's level and every background level may run here: a
    /// LAN client's world is the host's.
    pub(super) fn runs_levels(&self) -> bool {
        self.lan.client.is_none()
    }

    /// The server can open background levels before Game::server is
    /// installed. Scripted runs stay read-only.
    pub(super) fn writable_levels(&self) -> bool {
        self.settings_path.is_some() || self.server.is_some() || self.world.writes_records()
    }

    /// Loads dimension `d` from its save as a background level (nothing of
    /// it loads until a ticket asks). Returns its index.
    pub(super) fn open_level(&mut self, d: Dimension) -> usize {
        if let Some(i) = self.level_index(d) {
            return i;
        }
        self.add_level(Loader::new(self).open(
            &self.storage,
            &self.overworld_props,
            &self.agents.offline,
            &self.portal_arrivals,
            d,
        ))
    }

    pub(super) fn add_level(&mut self, (level, notice): (Level, Option<String>)) -> usize {
        let i = self.levels.len();
        self.levels.push(level);
        if let Some(notice) = notice {
            if self.unattended {
                self.across.load_notices.push(notice);
            } else {
                self.report_load_damage(&notice);
            }
        }
        i
    }

    /// Opens the background levels something waits for: travellers bound
    /// there ([`super::portal_travel::PortalArrival`]), portals a refused
    /// trip owes the Nether, and pearls of players in the game waiting for
    /// the level they fly in. Java's levels are always loaded; these load
    /// once they have something to do.
    pub(super) fn open_waiting_levels(&mut self) {
        if !self.runs_levels() {
            return;
        }
        self.retarget_spawn_arrivals();
        let agents = &self.agents;
        let pearls = self.owned_pearls.waiting_in(|id| agents.online(id));
        let live: Vec<Dimension> =
            std::iter::once(self.dimension).chain(self.levels.iter().map(|l| l.dimension)).collect();
        for d in waiting_levels(&self.portal_arrivals, !self.owed_portals.is_empty(), &pearls, &live) {
            self.open_level(d);
        }
        // v1.10 Track 1: and those players travel to.
        let trips: Vec<Dimension> = self.player_trips.iter().map(|t| t.to).collect();
        for d in trips {
            if d != self.dimension && self.level_index(d).is_none() {
                self.open_level(d);
            }
        }
    }

    /// v1.0 final F11: when a world opens, the levels whose saved tickets
    /// (`chunk_tickets`, Java's `activateAllDeactivatedTickets`) are still
    /// running, and those something waits for.
    pub(super) fn open_ticketed_levels(&mut self) {
        if !self.runs_levels() {
            return;
        }
        for d in crate::world::custom_dimension::all() {
            if d == self.dimension {
                continue;
            }
            // A level with no running chunks can still hold another
            // level's POI tickets. Open it for share_foreign_claims.
            let keeps = |props: &std::collections::BTreeMap<String, String>| {
                props.contains_key(TICKETS_KEY)
                    || props.contains_key(voxelcraft::world::border::FORCED_KEY)
                    || crate::entity::Entities::has_saved_away_claims(props)
            };
            let ticketed = match d {
                Dimension::Overworld => keeps(&self.overworld_props),
                _ => {
                    if dimension::blocked_folder(&self.storage, d).is_some() {
                        continue;
                    }
                    let storage = dimension::storage_for(&self.storage, d);
                    storage.exists()
                        && storage.load_level().or_else(|_| storage.load_level_old()).is_ok_and(|l| {
                            if d == Dimension::Nether {
                                self.unopened_nether_border = crate::world::border::WorldBorder::from_props(&l.props);
                            }
                            keeps(&l.props)
                        })
                }
            };
            if ticketed {
                self.open_level(d);
            }
        }
        self.open_waiting_levels();
    }

    /// R13b: a villager keeps the POI tickets of memories from the
    /// dimension it left (Java's tickets stay with that dimension's
    /// `PoiManager` until the memory is forgotten): each tick every level
    /// learns the tickets the other levels' villagers hold on its POIs.
    pub(super) fn share_foreign_claims(&mut self) {
        let mut away = self.mobs.entities.away_claims();
        for l in &self.levels {
            away.extend(l.entities.away_claims());
        }
        let here = self.dimension;
        self.mobs.entities.set_foreign_claims(away.iter().filter(|(d, _)| *d == here).map(|(_, c)| *c));
        for l in &mut self.levels {
            let d = l.dimension;
            l.entities.set_foreign_claims(away.iter().filter(|(e, _)| *e == d).map(|(_, c)| *c));
        }
    }

    /// Ticks the background levels that come before (`before`) or after the
    /// host's level in Java's level order.
    pub(super) fn tick_levels(&mut self, before: bool) {
        if !self.runs_levels() {
            return;
        }
        let here = order(self.dimension);
        // Opening a level from a command appends it. Walk the keys, not
        // the order of first visits. A newly opened level whose turn has
        // passed waits for the next tick. No indices survive a level tick.
        let mut previous = None;
        while let Some((key, i)) = self
            .levels
            .iter()
            .enumerate()
            .map(|(i, l)| (order(l.dimension), i))
            .filter(|(key, _)| (*key < here) == before && previous.is_none_or(|p| *key > p))
            .min()
        {
            previous = Some(key);
            self.with_level(i, |g| {
                g.tick_unattended();
                g.mod_level_tick();
            });
            let level = &mut self.levels[i];
            self.mobs.entities.reports.adopt(&mut level.entities.reports);
            self.world.reports.adopt(&mut level.world.reports);
        }
    }

    /// Each tick, before anything else in a level: its tickets count down
    /// (`purgeStaleTickets`, only where their chunk is loaded), and what
    /// they reach loads and ticks.
    pub(super) fn update_level_tickets(&mut self) {
        // v1.7 Track 5: a `FORCED` ticket at each chunk `/forceload` marked.
        self.tickets.set_forced(&self.world.forced);
        let world = &self.world;
        self.tickets.purge(|c| world.column_loaded(c.x * 16, c.y * 16));
        self.world.set_tickets(&self.tickets);
    }

    /// After the entities: the tickets pearls renewed this tick
    /// (`registerAndUpdateEnderPearlTicket`), which also reset the level's
    /// empty time.
    pub(super) fn take_pearl_tickets(&mut self) {
        for chunk in std::mem::take(&mut self.mobs.entities.pearl_tickets) {
            self.tickets.add_with_radius(TicketKind::EnderPearl, chunk, 2);
            self.empty_time.reset();
        }
    }

    /// `Entity.placePortalTicket`: a `PORTAL` ticket (radius 3) where
    /// something arrived through a portal, which keeps the chunks around it
    /// loaded and ticking for 300 ticks.
    pub(super) fn place_portal_ticket(&mut self, at: IVec3) {
        self.tickets.add_with_radius(TicketKind::Portal, chunk_at(at), 3);
    }

    /// Holds the ground around `target` (within `r` blocks) loaded until
    /// the work waiting on it is done (Java loads it at once).
    pub(super) fn hold_ground(&mut self, target: IVec3, r: i32) {
        self.tickets.add_with_radius(TicketKind::Load, chunk_at(target), (r + 15) / 16);
    }

    /// Whether the columns at `target` and `r` blocks around it are loaded.
    pub(super) fn ground_loaded(&self, target: IVec3, r: i32) -> bool {
        self.world.ground_loaded(target, r)
    }

    /// The work that waits for ground in this level: portals a refused trip
    /// owes the Nether, then travellers bound here, oldest first. Once none
    /// waits, the ground they held is let go.
    pub(super) fn resolve_waiting(&mut self) {
        self.build_ready_owed_portals();
        if self.portal_arrivals.iter().any(|a| a.to == self.dimension) {
            self.resolve_portal_arrivals(false);
        }
        let waits = self.portal_arrivals.iter().any(|a| a.to == self.dimension)
            || (self.dimension == Dimension::Nether && !self.owed_portals.is_empty());
        if !waits {
            self.tickets.remove_kind(TicketKind::Load);
        }
    }

    /// This level's input, moves, vitals and portals (`ServerPlayer.tick`).
    fn tick_level_players(&mut self, dt: f64) {
        self.tick_other_players(dt);
        self.guest_border_damage();
        self.guest_portals();
        self.finish_guest_advancements();
        self.ride_minecarts(Default::default());
    }

    /// One `ServerLevel.tick` of a background level, swapped in by
    /// [`Game::with_level`]: its tickets, then the world's ticks where they
    /// reach, then (until `emptyTime` reaches 300) its block entities and
    /// entities.
    fn tick_unattended(&mut self) {
        let dt = crate::simulation::TICK_SECONDS;
        let frozen = !self.tick_rate.runs_normally();
        self.set_interaction_rules();
        self.update_level_environment();
        if frozen {
            // New arrivals and forced chunks still need terrain. Do not
            // age the level's timed tickets until simulation resumes.
            self.tickets.set_forced(&self.world.forced);
            self.world.set_tickets(&self.tickets);
        } else {
            self.update_level_tickets();
        }
        // v1.10 Track 1: the LAN guests playing here (Java's level's own
        // players): their chunks load and tick round them, and they keep it
        // running (`emptyTime` stays 0 while it has players).
        let guests: Vec<(DVec3, bool)> = self
            .agents
            .players
            .values()
            .filter(|b| b.active)
            .map(|b| (b.agent.session.player.pos, b.agent.session.mode == voxelcraft::rules::GameMode::Spectator))
            .collect();
        let attended = !guests.is_empty();
        self.world.set_simulation_players_with_host(
            None,
            guests.iter().map(|g| g.0),
            std::iter::once(false).chain(guests.iter().map(|g| g.1)),
        );
        // v1.10 Track 6 (PLY-03d): spectators under
        // `spectators_generate_chunks` false load no chunks.
        let viewed = !self.world.is_background();
        if !viewed {
            let centers = self.agents.chunk_loading_positions(&self.gamerules);
            self.world.set_player_centers(&centers);
            self.world.update_background();
        }
        if attended {
            // What the guests' mobs spawn by and their clients are sent.
            if viewed && self.lan.host.is_none() {
                self.world.settle_light_for_ticks();
            } else {
                self.world.update_block_light();
            }
        }
        // v1.14 Track 4: its players pass their own night (`ServerLevel`'s
        // `SleepStatus`), in a frozen game too.
        if attended || self.straw_bed_waits() {
            self.update_sleep();
        }
        if viewed {
            self.update_weathering(!frozen);
        }
        if frozen {
            if attended {
                self.tick_level_players(dt);
                self.play_player_sounds();
                self.play_composter_events();
            }
            // As the host's level: `entityManager.tick` runs all the same.
            self.mobs.entities.ensure_mob_ids();
            self.mobs.entities.sync_chunk_entities(&mut self.world);
            if viewed {
                self.tick_particles();
            }
            return;
        }
        // `hasActiveTickets`, then `emptyTime`.
        let running = self.empty_time.tick(self.tickets.keep_active() || attended);
        if attended {
            self.tick_level_players(dt);
        }
        self.sync_owned_pearls();
        let ticks = self.environment_day_tick();
        let darken = crate::simulation::lighting::SpawnLight::for_dimension(
            self.dimension,
            ticks,
            self.weather.rain_level(),
            self.weather.thunder_level(),
        )
        .sky_darken;
        let sun_angle = self.dimension.visual_sun_angle(ticks);
        self.world.set_redstone_daylight(self.day_time, darken, sun_angle);
        // v1.10 Track 1: the guests here press plates and hold containers.
        let source = |s: &voxelcraft::session::PlayerSession| crate::world::vibration::EventSource {
            untargetable: s.mode.is_creative(),
            ..crate::world::vibration::EventSource::player(s.id, s.player.sneaking)
        };
        let pressing = self
            .agents
            .players
            .values()
            .filter(|b| {
                b.active
                    && b.agent.session.mode != voxelcraft::rules::GameMode::Spectator
                    && b.agent.session.vitals.health > 0.0
            })
            .map(|b| (b.agent.session.player.pos, b.agent.session.player.collision_shape(), source(&b.agent.session)));
        self.world.redstone_contacts_from(pressing, &self.mobs.entities);
        self.update_container_viewers();
        // v1.2 Track 4 (PLY-02c): falling blocks collide with boats,
        // shulkers and still happy ghasts.
        self.world.set_falling_solids(self.mobs.entities.collidable_boxes());
        // v1.12 Track 1: the border, then the game time and `/schedule` in
        // the Overworld (`ServerLevel.tickTime`).
        self.tick_border_and_time();
        crate::simulation::tick_unattended_world_rules_after_time(
            &mut self.world,
            self.gamerules.int("fire_spread_radius_around_player") != 0,
            self.gamerules.int("random_tick_speed") as u32,
            running,
        );
        self.resolve_shrieks();
        let block_pushes = self.world.take_block_pushes();
        self.mobs.entities.apply_block_pushes(&block_pushes);
        self.mobs.entities.stalactite_hits(self.world.stalactite_hits());
        for (cause, hits) in self.world.landing_impacts() {
            self.mobs.entities.falling_block_hits(hits, cause);
        }
        if running {
            self.world.tick_dispensed_entities_with(&mut self.mobs.entities, &mut []);
            self.tick_trial();
            self.tick_beacons();
            self.tick_conduits();
            self.tick_potent_sulfur();
            self.explode_anchors();
            // v1.12 Track 1: the omens of the guests here, in their own
            // level (`BadOmenMobEffect`, `RaidOmenMobEffect` with
            // `level.getRaids()`), and what this level's raids give them.
            self.tick_raid_omens();
            self.update_mobs(dt);
            self.apply_raid_outcomes();
            // v1.1 Track 6 (AUT-02): the hoppers after the entities, before
            // the moving blocks (Java's `tickBlockEntities`).
            self.world.tick_hopper_entities(&mut self.mobs.entities);
            // R15c (AUT-02): the moving pistons after the entities (the
            // host isn't in this level; v1.10 Track 1: its LAN guests are
            // pushed too); R15d (AUT-01b): the vibration listeners first,
            // with the entities' game events delivered.
            self.mobs.entities.flush_sculk_events(&mut self.world);
            self.world.tick_sculk();
            self.world.tick_daylight_detectors();
            self.world.tick_moving_pistons();
            if self.world.has_entity_pushes() {
                for bot in self.agents.players.values_mut().filter(|b| b.active) {
                    crate::world::piston::push_player(&self.world, &mut bot.agent.session.player);
                }
                self.mobs.entities.apply_piston_pushes(&self.world);
            }
        } else {
            // `entityManager.tick` runs whatever `emptyTime` says: entities
            // leave with their chunks and come back with them.
            self.mobs.entities.sync_chunk_entities(&mut self.world);
            self.resolve_waiting();
            let ctx = self.entity_ctx();
            self.tick_siege(&ctx);
        }
        self.spawn_world_drops();
        self.take_pearl_tickets();
        if attended {
            // v1.10 Track 1: its guests hear its blocks and see its
            // particles ([`Game::with_level`] taps the audio for them).
            self.play_player_sounds();
            self.play_notes();
            // v1.12 Track 1: its crafters, composters, dispensers, brewing
            // stands and blocks lost to support too (`ServerLevel.levelEvent`
            // reaches the players of the level it happens in).
            self.play_crafter_events();
            self.play_composter_events();
            self.play_brews_done();
            if viewed {
                self.tick_particles();
            } else {
                self.forward_guest_particles();
            }
        }
        self.discard_presentation();
    }

    /// v1.10 Track 1: the particles of a level the host isn't in, for the
    /// guests playing there.
    fn forward_guest_particles(&mut self) {
        while let Some(request) = self.world.particles.pop() {
            if let Some(j) = request.to_json() {
                self.lan.effects.push((request.pos(), j));
            }
        }
        while let Some(request) = self.mobs.entities.particles.pop() {
            if let Some(j) = request.to_json() {
                self.lan.effects.push((request.pos(), j));
            }
        }
        if self.lan.effects.len() > 4096 {
            let extra = self.lan.effects.len() - 4096;
            self.lan.effects.drain(..extra);
        }
    }

    /// Discard events already forwarded to guests. A level with local
    /// views still owes its meshes to the next frame.
    fn discard_presentation(&mut self) {
        let w = &mut self.world;
        w.notes.clear();
        w.custom_notes.clear();
        w.records.clear();
        w.records_started.clear();
        w.page_turns.clear();
        w.chorus_events.clear();
        w.soul_sounds.clear();
        w.trip_sounds.clear();
        w.event_sounds.clear();
        w.lock_sounds.clear();
        w.brews_done.clear();
        w.particles.drain().for_each(drop);
        drop(w.take_sculk_sounds());
        drop(w.take_lid_cues());
        drop(w.take_shulker_cues());
        drop(w.take_crafter_events());
        drop(w.take_composter_cues());
        drop(w.take_cue_sounds());
        drop(w.take_pitched_cue_sounds());
        drop(w.take_break_sounds());
        drop(w.take_bone_meal_sounds());
        if w.is_background() {
            w.clear_mesh_updates();
        }
        self.mobs.entities.clear_pending_sounds();
    }

    /// v1.0 final F11: a pearl of the host's landed in a level the host
    /// isn't in (`ThrownEnderpearl.onHit` teleports its owner across when
    /// `isAllowedToTeleportOwner`: `canUsePortal(true)`, alive and not
    /// sleeping). The host goes once the levels have ticked.
    pub(super) fn pearl_owner_away(&mut self, owner: crate::entity::PlayerId, pos: DVec3) {
        // v1.0 second gap round R12: the 5% endermite, in this (the pearl's)
        // level at the thrower's coordinates in theirs.
        let thrower = if owner == crate::entity::PlayerId::HOST {
            (!self.session.vitals.is_dead() && self.session.mode != voxelcraft::rules::GameMode::Spectator)
                .then(|| (self.session.player.pos, self.session.player.forward().as_dvec3()))
        } else {
            self.bot_anywhere(owner)
                .filter(|b| {
                    b.active
                        && !b.agent.session.vitals.is_dead()
                        && b.agent.session.mode != voxelcraft::rules::GameMode::Spectator
                })
                .map(|b| (b.agent.session.player.pos, b.agent.session.player.forward().as_dvec3()))
        };
        if let Some((at, look)) = thrower {
            let spawn_mobs = self.gamerules.bool("spawn_mobs");
            self.mobs.entities.monster_spawning = self.gamerules.bool("spawn_monsters");
            self.mobs.entities.pearl_endermite_away(at, look, spawn_mobs);
        }
        if owner == crate::entity::PlayerId::HOST {
            self.pearl_trip = Some((self.dimension, pos));
        } else {
            // This player travels after the levels finish ticking.
            self.guest_pearls.push((owner, self.dimension, pos));
        }
    }

    /// Takes the host to where their pearl landed in another level.
    pub(super) fn take_pearl_trip(&mut self) {
        let Some((to, pos)) = self.pearl_trip.take() else { return };
        if to == self.dimension
            || self.session.vitals.is_dead()
            || self.session.sleeping.is_some()
            || self.arrival.is_some()
            || self.credits.is_some()
        {
            return;
        }
        self.switch_dimension(to, dimension::Arrival::Pearl { pos });
    }

    /// The pearls `owner` has thrown, wherever they fly, as their player
    /// data saves them.
    pub(super) fn saved_pearls(&self, owner: crate::entity::PlayerId) -> Option<serde_json::Value> {
        let levels = std::iter::once((self.dimension, &self.mobs.entities))
            .chain(self.levels.iter().map(|l| (l.dimension, &l.entities)));
        self.owned_pearls.save_levels(levels, owner)
    }
}

#[cfg(test)]
mod tests {
    use super::super::dimension::{OwedPortal, owed_portals_text, parse_owed_portals};
    use super::super::portal_travel::{PortalArrival, Route, arrivals_text, parse_arrivals};
    use super::*;
    use crate::world::portal::PortalTrip;

    #[test]
    fn a_reload_restores_distant_villagers_poi_tickets_without_loading_their_chunks() {
        use super::super::mods::tests::Folder;
        use super::super::server::tests::start_test_server;
        use crate::entity::{MobKind, PlayerId, minecart::CartKind};
        use crate::world::block::Block;

        let folder = Folder::new("distant-villagers");
        let mut game = start_test_server(&folder.0);
        let home = IVec3::new(4, 240, 4);
        let bell = home + IVec3::X * 6;
        game.world.load_ground_now(home, 0);
        for p in [home - IVec3::X, home, bell] {
            game.world.set_block(p - IVec3::Y, Block::STONE);
        }
        assert!(game.world.place_colored_bed(home - IVec3::X, IVec3::X, voxelcraft::color::DyeColor::Red));
        game.world.set_block(bell, Block::BELL);

        // Save the home owner in the level file and the bell's visitor
        // in a region record. Neither destination has a chunk ticket.
        for d in [Dimension::Nether, Dimension::End] {
            let i = game.open_level(d);
            let e = &mut game.mobs.entities;
            let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, home.as_dvec3());
            e.spawn(MobKind::Villager, home.as_dvec3());
            let passenger = e.mobs.last_mut().unwrap();
            passenger.riding = Some(boat);
            let v = passenger.villager.as_mut().unwrap();
            v.home = (d == Dimension::Nether).then_some(home);
            v.meeting = (d == Dimension::End).then_some(bell);
            let trip = e.take_vehicle(boat).unwrap();
            let level = &mut game.levels[i];
            let arrival = IVec3::new(200, 64, 200);
            if d == Dimension::Nether {
                level.world.load_ground_now(arrival, 0);
            }
            level.entities.arrive(&trip.batch, arrival.as_dvec3(), None, 0.0, false);
            assert!(level.tickets.save().is_none());
            assert_eq!(level.entities.away_claims().len(), 1);
        }
        assert!(game.stop_server());
        for d in [Dimension::Nether, Dimension::End] {
            let props = dimension::storage_for(&game.storage, d).load_level().unwrap().props;
            assert_eq!(props["stored_index"].is_empty(), d == Dimension::Nether);
        }
        drop(game);

        let mut game = start_test_server(&folder.0);
        game.world.load_ground_now(home, 0);
        for d in [Dimension::Nether, Dimension::End] {
            let level = &game.levels[game.level_index(d).unwrap()];
            assert!(!level.world.column_loaded(200, 200));
        }
        game.share_foreign_claims();
        let e = &mut game.mobs.entities;
        let id = e.create_or_extend_raid(&game.world, PlayerId::HOST, home + IVec3::Z, 0, true).unwrap();
        assert_eq!(e.raids.get(id).unwrap().center, home + IVec3::X * 3);
        assert!(game.stop_server());
    }

    #[test]
    fn missing_packs_keep_travellers_without_opening_a_level() {
        let text = r#"[{"to":"demo:away/land","route":"at","pos":[1,2,3],"batch":[["items","[]"]]}]"#;
        let arrivals = parse_arrivals(text);
        assert_eq!(arrivals.len(), 1);
        assert_eq!(arrivals[0].to.name(), "demo:away/land");
        assert!(waiting_levels(&arrivals, false, &[], &[]).is_empty());
        assert_eq!(parse_arrivals(&arrivals_text(&arrivals)), arrivals);
    }

    /// v1.0 final F11: a save from before F11 with entities waiting for
    /// other dimensions (Track F2's `portal_arrivals`), portals owed to the
    /// Nether (Track 8c's `owed_nether_portals`) and pearls waiting in a
    /// level (Track 8f's `ender_pearls` with their dimension) still reads,
    /// and each opens the level it waits for, where it is then resolved
    /// as soon as its ground loads.
    #[test]
    fn old_saves_waiting_work_opens_the_levels_it_waits_for() {
        let trip = PortalTrip::without_portal(IVec3::new(40, 70, -8));
        let arrivals = vec![
            PortalArrival {
                to: Dimension::Nether,
                route: Route::Nether(trip),
                width: 0.9,
                height: 1.4,
                yaw: 0.0,
                batch: vec![("nether_mobs".into(), "{}".into())].into(),
            },
            PortalArrival {
                to: Dimension::End,
                route: Route::EndSpawn { vel: DVec3::ZERO },
                width: 0.25,
                height: 0.25,
                yaw: 0.0,
                batch: Default::default(),
            },
        ];
        let arrivals = parse_arrivals(&arrivals_text(&arrivals));
        let owed =
            parse_owed_portals(&owed_portals_text(&[OwedPortal { target: IVec3::new(5, 64, 5), along_x: true }]));
        assert_eq!(owed.len(), 1);
        let mut pearls = crate::entity::saved_projectiles::OwnedPearls::default();
        let saved = serde_json::json!([{"owner": 0, "pos": [0.5, 80.0, 0.5], "motion": [1.0, 0.0, 0.0], "dimension": "overworld"}]);
        pearls.load(&saved, crate::entity::PlayerId::HOST);
        let waiting = pearls.waiting_in(|_| true);
        // In the End, with nothing else loaded: the Nether and the
        // Overworld open; the End is the host's.
        let open = waiting_levels(&arrivals, !owed.is_empty(), &waiting, &[Dimension::End]);
        assert_eq!(open, [Dimension::Nether, Dimension::Overworld]);
        // Already running: nothing more opens.
        assert!(
            waiting_levels(&arrivals, true, &waiting, &[Dimension::End, Dimension::Nether, Dimension::Overworld])
                .is_empty()
        );
        // Pearls of a player who isn't in the game wait with them.
        assert!(pearls.waiting_in(|_| false).is_empty());
    }

    #[test]
    fn levels_tick_in_javas_order() {
        assert!(order(Dimension::Overworld) < order(Dimension::Nether));
        assert!(order(Dimension::Nether) < order(Dimension::End));
    }
}
