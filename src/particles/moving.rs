//! v1.14 Track 8: how far a particle gets in a tick, as Java 26.4.1's
//! `Particle.move` has it (`Entity.collideBoundingBox`): blocks ahead hold
//! it, and a block its box is already in does not. Most of what blocks give
//! off starts that way, a hair off their face; the entities' mover pushed
//! it out through the block's top or bottom.

use glam::DVec3;

use super::Particle;
use crate::physics::{self, BlockSource, Collider, Shape};

/// Past this many blocks a tick nothing holds it. Java's limit is 100; the
/// blocks a move crosses are all read, so this bounds them.
const FASTEST: f64 = 8.0;

/// The part of `p`'s velocity it can move by. `near` is only for its room.
pub(super) fn allowed<W: BlockSource + ?Sized>(world: &W, p: &Particle, near: &mut Vec<Collider>) -> DVec3 {
    let way = p.velocity;
    if way == DVec3::ZERO || way.length_squared() >= FASTEST * FASTEST {
        return way;
    }
    let (min, max) = Shape::new(p.collision_size * 0.5, p.collision_size).aabb(p.pos);
    physics::colliders(world, min.min(min + way), max.max(max + way), near);
    physics::collide_with(near, min, max, way)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particles::{Kind, System, Texture};
    use crate::world::block::Block;
    use glam::IVec3;

    /// A block at the origin on a floor.
    struct One;
    impl BlockSource for One {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if p == IVec3::ZERO || p.y < 0 { Block::STONE } else { Block::AIR })
        }
    }

    /// Smoke starts 0.02 off a furnace's face, its box 0.1 each way: it
    /// climbs there, in front, and neither jumps to the top nor sinks.
    #[test]
    fn what_starts_against_a_block_rises_beside_it() {
        let mut system = System::new(3);
        for _ in 0..64 {
            let start = DVec3::new(0.5, 0.1, -0.02);
            let mut p = system.make(Kind::Smoke, start, DVec3::ZERO);
            for _ in 0..8 {
                let before = p.pos;
                assert!(p.tick(&One));
                assert!((p.pos.y - before.y).abs() < 0.06, "{} to {}", before, p.pos);
            }
            assert!(p.pos.y > start.y && p.pos.z < 0.1, "{}", p.pos);
        }
    }

    /// What is outside stays outside, however fast, up to Java's rule for
    /// the very fast.
    #[test]
    fn a_wall_holds_what_comes_at_it() {
        for speed in [0.05, 0.6, 3.0] {
            let mut p = Particle::new(DVec3::new(-0.6, 0.5, 0.5), Texture::Sprite(0));
            p.velocity.x = speed;
            for _ in 0..40 {
                p.lifetime = 100;
                p.gravity = 0.0;
                p.tick(&One);
                assert!(p.pos.x <= -0.1 + 1e-9, "{speed}: {}", p.pos);
            }
        }
        let mut p = Particle::new(DVec3::new(-0.6, 0.5, 0.5), Texture::Sprite(0));
        p.velocity.x = 9.0;
        p.tick(&One);
        assert!(p.pos.x > 8.0);
    }

    /// The pool's ticks keep one list, which a crowd doesn't grow.
    #[test]
    fn a_crowd_moves_in_the_same_room() {
        let mut system = System::new(4);
        for _ in 0..500 {
            let p = system.make(Kind::Poof, DVec3::new(0.5, 1.2, 0.5), DVec3::ZERO);
            system.pool.spawn(p);
        }
        let room = system.pool.near.capacity();
        for _ in 0..10 {
            system.pool.tick(&One);
        }
        assert_eq!(system.pool.near.capacity(), room);
    }
}
