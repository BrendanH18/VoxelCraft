//! v1.14 Track 5: zombified piglins out of Nether portals (Java 26.4.1
//! `NetherPortalBlock.randomTick`).
//!
//! In the Overworld (`NETHER_PORTAL_SPAWNS_PIGLINS`), while monsters spawn
//! and outside Peaceful, a portal block's random tick has 1, 2 or 3 chances
//! in 2000 on Easy, Normal and Hard to send a zombified piglin through, if a
//! player is within the 128 blocks natural spawning asks for. It stands on
//! the block under the portal, if one may stand there, and its portal
//! cooldown is set, so it doesn't walk straight back.
//!
//! The world makes the draw (`World::tick_portal`) and the mob pass,
//! which knows the rules and the players, does the rest.

use super::portal_travel::ENTITY_PORTAL_COOLDOWN;
use super::{Cry, Ctx, Entities, EntityEvent, MobKind, MobSound};
use crate::simulation::difficulty::Difficulty;
use crate::world::World;
use crate::world::portal::is_portal;
use glam::{DVec3, IVec3};

/// `ChunkMap.playerIsCloseEnoughForSpawning`: across from the chunk's middle.
const PLAYER_REACH: f64 = 128.0;

impl Entities {
    /// The portal blocks whose tick drew low enough for some difficulty.
    pub(super) fn emerge_from_portals(&mut self, world: &mut World, ctx: &Ctx, difficulty: Difficulty) {
        if world.portal_piglins.is_empty() {
            return;
        }
        for (p, draw) in std::mem::take(&mut world.portal_piglins) {
            let chance = match difficulty {
                Difficulty::Peaceful => 0,
                Difficulty::Easy => 1,
                Difficulty::Normal => 2,
                Difficulty::Hard => 3,
            };
            if draw < chance && ctx.spawning && self.monster_spawning && player_near(ctx, p) {
                self.emerge(world, p);
            }
        }
    }

    fn emerge(&mut self, world: &World, portal: IVec3) {
        let mut floor = portal;
        while world.get_block(floor).is_some_and(is_portal) {
            floor -= IVec3::Y;
        }
        let kind = MobKind::ZombifiedPiglin;
        if !world.get_block(floor).is_some_and(|b| super::monster_spawns::valid_spawn_floor(b, kind)) {
            return;
        }
        let cell = floor + IVec3::Y;
        self.spawn(kind, cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        let i = self.mobs.len() - 1;
        self.finalize_company(Some(world.biome_at(cell)), i);
        self.mobs[i].portal_cooldown = ENTITY_PORTAL_COOLDOWN;
        // `entity.getVehicle()`: a baby's chicken.
        if let Some(chicken) = self.mobs[i].riding.and_then(|v| self.mount_mut(v)) {
            chicken.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
        }
        // `EntityType.spawn` ends with `playAmbientSound`.
        let m = &self.mobs[i];
        let sound = if m.baby { MobSound::Baby(kind, Cry::Ambient) } else { MobSound::Ambient(kind) };
        self.pending_sounds.push(EntityEvent::Sound { sound, pos: m.pos });
    }
}

fn player_near(ctx: &Ctx, p: IVec3) -> bool {
    let middle = DVec3::new(f64::from((p.x >> 4) * 16 + 8), 0.0, f64::from((p.z >> 4) * 16 + 8));
    ctx.players
        .iter()
        .any(|t| !t.spectator && (t.pos - middle).with_y(0.0).length_squared() < PLAYER_REACH * PLAYER_REACH)
}
