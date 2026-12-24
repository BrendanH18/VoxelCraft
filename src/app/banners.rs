//! Banners and (v0.16 Track C) mob heads draw as free-standing models, as
//! Java's `BannerRenderer` and `SkullBlockRenderer` draw them, within the
//! block entity view distance of the camera, and (v1.0 second gap round
//! R5) decorated pots' sherd sides.

use glam::DVec3;

use super::Game;
use crate::render::BlockModel;

/// `BlockEntityRenderer.getViewDistance`'s default, in blocks.
const VIEW_DISTANCE: f64 = 64.0;

impl Game {
    /// Banners within the view distance of `camera` (each split-screen view
    /// has its own).
    pub(super) fn banner_models(&self, camera: DVec3, alpha: f64) -> Vec<BlockModel> {
        let eye = camera;
        self.world
            .banners()
            // Beacons share the index for LAN replicas; their beams draw elsewhere.
            .filter(|(_, block)| *block != crate::world::beacon::BEACON && !crate::world::conduit::owns(block.0))
            .filter(|(cell, _)| (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(eye) < VIEW_DISTANCE.powi(2))
            .map(|(cell, block)| {
                let centre = cell.as_dvec3() + DVec3::splat(0.5);
                BlockModel {
                    outline: None,
                    loose: None,
                    min: cell.as_dvec3(),
                    size: 1.0,
                    block,
                    sky_light: crate::entity::sky_light(&self.world, centre),
                    block_light: self.torch_light(centre),
                    yaw: 0.0,
                    icon: None,
                    orient: None,
                    tint: [255; 4],
                    glint: false,
                    translucent: false,
                    mesh: None,
                    transform: None,
                    patterns: self.world.banner_entity(cell).and_then(|e| e.patterns),
                    lid: None,
                    swing: None,
                }
            })
            .chain(self.pot_models(camera, alpha))
            .collect()
    }

    /// v1.0 second gap round R5: decorated pots with sherd sides within the
    /// view distance, drawn as their sides over the chunk mesh's pot.
    /// v1.2 Track 6 (BLD-05b): a wobbling pot's sides turn with it.
    fn pot_models(&self, camera: DVec3, alpha: f64) -> impl Iterator<Item = BlockModel> + '_ {
        use voxelcraft::inventory::components::Payload;
        self.world
            .sherd_pots()
            .filter(move |(cell, ..)| {
                (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(camera) < VIEW_DISTANCE.powi(2)
            })
            .map(move |(cell, _, d)| {
                let centre = cell.as_dvec3() + DVec3::splat(0.5);
                BlockModel {
                    outline: None,
                    loose: None,
                    min: cell.as_dvec3(),
                    size: 1.0,
                    block: self.world.get_block(cell).unwrap_or(crate::world::block::Block::AIR),
                    sky_light: crate::entity::sky_light(&self.world, centre),
                    block_light: self.torch_light(centre),
                    yaw: self.world.pot_wobble(cell).map_or(0.0, |w| -w.turn(alpha as f32)),
                    icon: None,
                    orient: None,
                    tint: [255; 4],
                    glint: false,
                    translucent: false,
                    mesh: None,
                    transform: None,
                    patterns: Payload::Pot(Box::new(d)).intern(),
                    lid: None,
                    swing: None,
                }
            })
    }
}
