//! v1.14 Track 19: what the things that roll, hang and stand need of the
//! world before a view is drawn, since [`Entities::mesh`] has none to look
//! in: how a minecart lies on its rails, and the light where a crystal,
//! frame, painting, armor stand or the far end of a lead is (and who holds
//! it, [`super::leash::hold`]). Java reads
//! them as it extracts each frame (`EntityRenderer.extractRenderState`,
//! `getPackedLightCoords`), so a guest's copies, which never tick, and a
//! split-screen seat's view are lit as the host's are.

use glam::DVec3;

use super::Entities;
use super::leash::hold::Roper;
use crate::world::World;

/// How far from the camera anything here is still drawn (`EntityTypes`
/// tracks none of them past 10 chunks, crystals past 16).
const REACH: f64 = 256.0;

/// Sky and block light, 0 to 1, of the cell `p` is in.
fn light_at(world: &World, p: DVec3) -> (f32, f32) {
    (super::sky_light(world, p), f32::from(world.block_light(p.floor().as_ivec3())) / 15.0)
}

impl Entities {
    /// Settles them for a view from `camera`, `alpha` of the way through
    /// the tick; `ropers` are the players it shows and its own, who may
    /// have something on a lead.
    pub fn settle(&mut self, world: &World, camera: DVec3, ropers: &[Roper], alpha: f64) {
        let near = |p: DVec3| p.distance_squared(camera) < REACH * REACH;
        let (aboard, alpha) = (alpha, self.resting(alpha));
        for cart in self.minecarts.iter_mut().filter(|c| near(c.pos)) {
            cart.pose_on_rail(world, if cart.occupied() { aboard } else { alpha });
        }
        self.hold_leads(ropers, near, |p| light_at(world, p), alpha);
        // `EntityDimensions.scalable(2, 2)`: the eyes are 0.85 of the way up.
        for c in self.crystals.list.iter_mut().filter(|c| near(c.pos)) {
            c.light = light_at(world, c.pos + DVec3::Y * 1.7);
        }
        for d in self.decor.iter_mut().filter(|d| near(d.pos)) {
            d.settle_light(|p| light_at(world, p), alpha);
        }
    }
}
