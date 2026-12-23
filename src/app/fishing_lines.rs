//! v1.14 Track 19: the light what flies is drawn in.

use glam::DVec3;

/// `LevelRenderer.getLightColor` at `pos` for the entity models: sky and
/// block light, 255 for 15.
pub(super) fn light_at(world: &crate::world::World, pos: DVec3) -> [u8; 2] {
    let sky = crate::entity::sky_light(world, pos).clamp(0.0, 1.0);
    [(sky * 255.0).round() as u8, world.block_light(pos.floor().as_ivec3()).min(15) * 17]
}
