//! v1.14 Track 16: what makes a debug world more than its land
//! ([`crate::world::debug_world`]): the rules, time and game mode it starts
//! with (`MinecraftServer.setupDebugLevel`), its entities, and that it is
//! frozen each time it opens (`createLevels`).

use glam::DVec3;

use super::Game;
use crate::simulation::difficulty::Difficulty;
use crate::world::debug_world::SPAWN;
use crate::world::world_type::WorldKind;
use voxelcraft::rules::GameMode;

/// `ClockTimeMarkers.NOON`, 6,000 of a day's 24,000 ticks.
const NOON: f64 = 0.25;
/// The rules `setupDebugLevel` turns off.
const RULES_OFF: [&str; 4] = ["advance_weather", "advance_time", "spawn_wandering_traders", "tnt_explodes"];

impl Game {
    /// Whether this is a world of Debug Mode, in any of its dimensions.
    pub(super) fn is_debug_world(&self) -> bool {
        self.world.generator.options().kind == WorldKind::Debug
    }

    /// Spectators start above the grid. For other players the ordinary
    /// spawn search finds the grid or the barrier floor.
    pub(super) fn debug_arrival(&self, mode: GameMode) -> Option<DVec3> {
        (self.world.generator.is_debug() && mode == GameMode::Spectator)
            .then(|| SPAWN.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }

    /// Sets up a debug world as it opens. A LAN guest has the host's.
    pub(super) fn set_up_debug_world(&mut self, new: bool) {
        if !self.is_debug_world() || self.lan.client.is_some() {
            return;
        }
        if new {
            (self.difficulty, self.difficulty_locked) = (Difficulty::Normal, true);
            for rule in RULES_OFF {
                if let Err(e) = self.gamerules.set(rule, "false") {
                    log::error!("{e}");
                }
            }
            self.day_time = NOON;
            self.default_mode = GameMode::Spectator;
            self.lan.mode = GameMode::Spectator;
            if self.has_host() {
                // `CreateWorldScreen.createLevelSettings` allows commands in
                // one; a server has its operators.
                self.allow_commands = true;
                self.session.set_mode(GameMode::Spectator);
            }
            // They stand in the Overworld, which the entities of another
            // level aren't in.
            if self.world.generator.is_debug() {
                self.mobs.entities.place_debug_grid();
            }
        }
        self.tick_rate.set_frozen(true);
    }
}

#[cfg(test)]
mod tests;
