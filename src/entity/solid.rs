//! v1.0 round 2 R1: the entities a player collides with
//! (`EntityGetter.getEntityCollisions` with `Entity.canCollideWith`): boats
//! and rafts (`AbstractBoat.canBeCollidedWith`), living shulkers
//! (`Shulker.canBeCollidedWith`) and adult happy ghasts, which a player
//! collides with from above (`HappyGhast.canBeCollidedWith` on the client:
//! the player's feet at or over the ghast's top) or while the ghast holds
//! still (`isOnStillTimeout`). Minecarts and every other entity don't
//! collide. A player's own vehicle is left out
//! (`isPassengerOfSameVehicle`).

use glam::DVec3;

use super::{Entities, MobKind};
use crate::player::Player;

/// How far past the player's box to look: well beyond a tick's move and
/// Auto-Jump's look-ahead (`max(speed * 7, move)`).
const REACH: f64 = 8.0;

impl Entities {
    /// The collision boxes of the entities `player` collides with near it,
    /// for [`Player::solid_entities`].
    pub fn solid_boxes_for(&self, player: &Player) -> Vec<(DVec3, DVec3)> {
        let (min, max) = player.collision_shape().aabb(player.pos);
        let (lo, hi) = (min - DVec3::splat(REACH), max + DVec3::splat(REACH));
        let near = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && b.cmpgt(lo).all();
        let mut out = Vec::new();
        for cart in &self.minecarts {
            if cart.kind.boat().is_some() && player.vehicle != Some(cart.id) && near(cart.aabb()) {
                out.push(cart.aabb());
            }
        }
        for m in &self.mobs {
            if !m.alive() {
                continue;
            }
            let solid = match m.kind {
                MobKind::Shulker => true,
                MobKind::HappyGhast if !m.baby => {
                    let (_, top) = m.aabb();
                    player.pos.y >= top.y || m.happy_ghast.as_ref().is_some_and(|g| g.still())
                }
                _ => false,
            };
            if solid && near(m.aabb()) {
                out.push(m.aabb());
            }
        }
        out
    }

    /// v1.1 Track 5: whether an entity a block query collides with
    /// (`EntitySelector.CAN_BE_COLLIDED_WITH`, `canBeCollidedWith(null)`
    /// on the server: boats and rafts, living shulkers, adult happy ghasts
    /// holding still) overlaps `min..max` (`getEntityCollisions` inflates
    /// the box by 1e-7), as `level.noCollision(aabb)` sees it.
    pub fn collidable_in(&self, min: DVec3, max: DVec3) -> bool {
        let (lo, hi) = (min - DVec3::splat(1.0e-7), max + DVec3::splat(1.0e-7));
        let hits = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && b.cmpgt(lo).all();
        self.minecarts.iter().any(|c| c.kind.boat().is_some() && hits(c.aabb()))
            || self.mobs.iter().any(|m| {
                m.alive()
                    && match m.kind {
                        MobKind::Shulker => true,
                        MobKind::HappyGhast => !m.baby && m.happy_ghast.as_ref().is_some_and(|g| g.still()),
                        _ => false,
                    }
                    && hits(m.aabb())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::minecart::CartKind;

    #[test]
    fn boats_shulkers_and_ghasts_stood_on_collide_and_carts_do_not() {
        let mut e = Entities::new(1);
        let player = Player::new(DVec3::new(0.5, 64.0, 0.5));
        e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(2.5, 64.0, 0.5));
        e.spawn_cart(CartKind::Rideable, DVec3::new(-2.5, 64.0, 0.5));
        e.spawn(MobKind::Shulker, DVec3::new(0.5, 64.0, 3.5));
        e.spawn(MobKind::Cow, DVec3::new(0.5, 64.0, -3.5));
        e.spawn(MobKind::HappyGhast, DVec3::new(0.5, 66.0, 0.5));
        e.spawn(MobKind::Shulker, DVec3::new(100.5, 64.0, 0.5));
        let boxes = e.solid_boxes_for(&player);
        assert_eq!(boxes.len(), 2, "the boat and the near shulker: {boxes:?}");
        assert!(boxes.contains(&e.minecarts[0].aabb()));
        // From above, the ghast is solid.
        let mut above = Player::new(DVec3::new(0.5, 66.0 + 4.0 + 0.01, 0.5));
        above.pos.y = e.mobs[2].aabb().1.y;
        assert!(e.solid_boxes_for(&above).contains(&e.mobs[2].aabb()));
        // A rider's own boat is not.
        let mut rider = Player::new(DVec3::new(0.5, 64.0, 0.5));
        rider.vehicle = Some(e.minecarts[0].id);
        assert_eq!(e.solid_boxes_for(&rider).len(), 1);
    }
}
