//! A level with a local camera streams once per frame, even while paused.
//! Its simulation still runs in the normal level tick, once per tick.

use super::{Game, Place};
use crate::app::STREAM_LIGHT_BUDGET;
use crate::app::levels::Level;
use crate::world::World;

impl Game {
    fn visit_levels(&mut self, include: impl Fn(&Self, &Level) -> bool, mut visit: impl FnMut(&mut Self)) {
        visit(self);
        for i in 0..self.levels.len() {
            if include(self, &self.levels[i]) {
                self.with_level(i, &mut visit);
            }
        }
    }

    /// Visit each level with a local view exactly once. Multiple seats can
    /// share one world, and a travelling seat has no camera yet.
    pub(in crate::app) fn for_viewed_levels(&mut self, visit: impl FnMut(&mut Self)) {
        self.visit_levels(|game, level| game.split.views_level(&level.players), visit);
    }

    /// Waypoints and player events also reach levels with no local camera.
    pub(in crate::app) fn for_occupied_levels(&mut self, visit: impl FnMut(&mut Self)) {
        self.visit_levels(|_, level| level.attended(), visit);
    }

    /// Observe changes before streaming and again after the frame's ticks,
    /// which can move any player (including the host) to another level.
    fn update_views(&mut self) -> u32 {
        let mut count = 1;
        for level in &mut self.levels {
            let viewed = self.split.views_level(&level.players);
            level.set_viewed(viewed);
            count += u32::from(viewed);
        }
        count
    }

    pub(in crate::app) fn stream_viewed_levels(&mut self) {
        let count = self.update_views();
        self.for_viewed_levels(|game| game.stream_level(count));
    }

    fn stream_level(&mut self, count: u32) {
        // Use the first follower as the primary eye in a level without
        // the host. Never add a loading centre at the absent host's feet.
        let (primary, viewers, passive) = {
            let eye = |s: &voxelcraft::session::PlayerSession| {
                (s.player.pos, self.lan.client.is_some() || self.gamerules.generates_chunks(s.mode))
            };
            let mut eyes = self.followed_here().map(|(_, b)| eye(&b.agent.session));
            let primary =
                if self.host_here() { eye(&self.session) } else { eyes.next().expect("viewed level has a camera") };
            let (mut viewers, mut passive) = (Vec::new(), Vec::new());
            for (pos, loads) in eyes {
                if loads { viewers.push(pos) } else { passive.push(pos) }
            }
            (primary, viewers, passive)
        };
        self.world.set_split_viewers(&viewers, &passive);
        self.world.set_spectator_view(!primary.1);
        if self.unattended {
            // Bound the additional terrain stores. Simulation distance,
            // LAN subscriptions and ticket radii remain independent.
            let distance = (self.settings.render_distance / 2).max(2);
            if self.world.render_distance() != distance {
                self.world.set_render_distance(distance);
            }
            self.world.set_simulation_distance(self.settings.simulation_distance);
        }
        self.world.set_stream_shares(count);
        self.world.set_stream_light_budget(Some(STREAM_LIGHT_BUDGET / count));
        self.world.set_biome_blend(self.settings.biome_blend);
        self.world.set_fluid_detail(
            self.settings.enhanced_graphics
                && self.renderer.get().is_some_and(|r| r.effects_supported)
                && self.settings.effects.water != crate::render::Quality::Off,
        );
        self.world.sync_pack_tints();
        let agents = self.agents.chunk_loading_positions(&self.gamerules);
        if self.unattended {
            self.world.update_viewed(primary.0, &agents);
        } else {
            self.world.update_players(primary.0, &agents);
        }
    }

    pub(in crate::app) fn sync_viewed_meshes(&mut self) {
        self.update_views();
        let mut others = Vec::new();
        for level in &mut self.levels {
            if !level.world.is_background() {
                self.renderer.sync_terrain(&mut level.world);
                others.push(level.dimension);
            }
        }
        self.renderer.sync_terrain(&mut self.world);
        self.renderer.retain_terrain(self.dimension, &others);
    }

    /// A screenshot must see the seat's finished terrain too. Unviewed
    /// levels can be busy with ticket work for as long as they need.
    fn all_views_ready(&self, ready: fn(&World) -> bool) -> bool {
        self.arrival.is_none()
            && ready(&self.world)
            && self.followed().all(|(name, _)| match self.place_of(name) {
                Some(Place::Here) => true,
                Some(Place::Level(i)) => ready(&self.levels[i].world),
                _ => false,
            })
    }

    pub(in crate::app) fn views_streamed(&self) -> bool {
        self.all_views_ready(World::view_streamed)
    }

    pub(in crate::app) fn views_settled(&self) -> bool {
        self.all_views_ready(World::view_meshed)
    }
}
