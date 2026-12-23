//! v1.14 Track 5: what a player's feet do to the blocks under them: turtle
//! eggs (`TurtleEggBlock.stepOn` and `fallOn`) and farmland
//! (`FarmlandBlock.fallOn`). Every player's tick calls these: the host's, a
//! split-screen seat's, a LAN guest's and a CLI agent's.

use glam::{DVec3, IVec3};

use super::PlayerSession;
use crate::rules::GameMode;
use crate::world::World;
use crate::world::turtle_trample::{FALL_ODDS, STEP_ODDS};

impl PlayerSession {
    /// `isUnderSpawnProtection`, which keeps a guest's feet off the blocks
    /// it may not break either.
    fn spawn_protects(&self, cell: IVec3) -> bool {
        self.protected_spawn.is_some_and(|(spawn, radius)| {
            let away = (cell - spawn).with_y(0).abs();
            away.max_element().unsigned_abs() <= radius
        })
    }

    /// After a tick's move on foot: `Block.stepOn` for the block stood on.
    pub fn tread(&self, world: &mut World) {
        let p = &self.player;
        if !p.on_ground || p.sneaking || p.vehicle.is_some() || self.mode == GameMode::Spectator {
            return;
        }
        let cell = p.on_pos_legacy(world);
        world.tread_on_turtle_eggs(cell, STEP_ODDS, || !self.spawn_protects(cell));
    }

    /// A landing after a fall of `fallen` blocks: `Block.fallOn`.
    pub fn land(&self, world: &mut World, fallen: f64) {
        if fallen <= 0.0 || self.mode == GameMode::Spectator {
            return;
        }
        let p = &self.player;
        let eggs = p.on_pos_legacy(world);
        world.tread_on_turtle_eggs(eggs, FALL_ODDS, || !self.spawn_protects(eggs));
        let soil = (p.pos - DVec3::Y * 0.1).floor().as_ivec3();
        let allowed = !self.spawn_protects(soil);
        world.player_landed(p.pos, p.collision_shape(), fallen, allowed, self.event_source());
    }
}
