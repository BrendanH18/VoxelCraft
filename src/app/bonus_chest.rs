//! v1.14 Track 16: when a new world gets its Bonus Chest
//! ([`crate::world::bonus_chest`]). Java places it while it creates the
//! world (`MinecraftServer.setInitialSpawn`), so it stands before anyone
//! joins and before the world is first saved.

use super::Game;
use crate::world::terrain::Dimension;
use crate::world::world_type::BonusChest;

/// A chest's height, `ChestBlock.SHAPE_SINGLE`.
const CHEST_HEIGHT: f64 = 14.0 / 16.0;

impl Game {
    /// Places the bonus chest a world still waits for, once its Overworld is
    /// loaded: as the game starts, or later in one that was made in another
    /// dimension. Java tries once, so where no column of the spawn's chunk
    /// takes the chest there is none.
    pub(super) fn settle_bonus_chest(&mut self) {
        if self.bonus_chest != BonusChest::Pending || self.lan.client.is_some() {
            return;
        }
        let here = self.dimension == Dimension::Overworld;
        let world = if here {
            &mut self.world
        } else {
            match self.levels.iter_mut().find(|l| l.dimension == Dimension::Overworld) {
                Some(level) => &mut level.world,
                None => return,
            }
        };
        let chest = world.place_bonus_chest(self.world_spawn);
        self.bonus_chest = BonusChest::Placed;
        let Some(at) = chest else {
            log::warn!("No room for the bonus chest at the world spawn");
            return;
        };
        log::info!("Placed the bonus chest at {}, {}, {}", at.x, at.y, at.z);
        // A new world's host is stood where there is room after this. One
        // saved before a crash that lost the level file alone has its place,
        // and is stood on the chest if that took its column.
        let host = &mut self.session.player;
        if here && host.pos.floor().as_ivec3() == at {
            host.pos.y = f64::from(at.y) + CHEST_HEIGHT;
        }
    }
}

#[cfg(test)]
mod tests;
