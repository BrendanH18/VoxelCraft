//! v1.14 Track 19: what the things that roll, hang and stand need of the
//! world before a view is drawn, since [`Entities::mesh`] has none to look
//! in: how a minecart lies on its rails, and the light where a crystal,
//! frame, painting, armor stand or the far end of a lead is. Java reads
//! them as it extracts each frame (`EntityRenderer.extractRenderState`,
//! `getPackedLightCoords`), so a guest's copies, which never tick, and a
//! split-screen seat's view are lit as the host's are.

use glam::DVec3;

use super::Entities;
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
    /// the tick.
    pub fn settle(&mut self, world: &World, camera: DVec3, alpha: f64) {
        let near = |p: DVec3| p.distance_squared(camera) < REACH * REACH;
        for cart in self.minecarts.iter_mut().filter(|c| near(c.pos)) {
            cart.pose_on_rail(world, alpha);
            if let Some(end) = cart.leash_pos {
                cart.rope.light = light_at(world, end);
            }
        }
        // `LeashFenceKnotEntity` and a player's hand are both a hair from
        // the holder's eye, whose cell Java reads.
        for m in self.mobs.iter_mut().filter(|m| m.leash_pos.is_some_and(near)) {
            if let Some(end) = m.leash_pos {
                m.rope.light = light_at(world, end);
            }
        }
        // `EntityDimensions.scalable(2, 2)`: the eyes are 0.85 of the way up.
        for c in self.crystals.list.iter_mut().filter(|c| near(c.pos)) {
            c.light = light_at(world, c.pos + DVec3::Y * 1.7);
        }
        for d in self.decor.iter_mut().filter(|d| near(d.pos)) {
            d.settle_light(|p| light_at(world, p), alpha);
        }
    }
}
