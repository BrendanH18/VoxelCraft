//! v1.14 leftovers: the entities a spectator can see through that no command
//! lists, since they are gone in moments or keep no UUID: a ghast's
//! fireball, a shulker's bullet, wind charges, falling blocks and the
//! dragons no fight owns. Java 26.4.1's crosshair stops at each of them
//! (`Entity.isPickable`), as it does at a [`super::targets::Key`]'s.

use glam::DVec3;

use super::Entities;
use super::targets::{Placement, boxed};
use crate::datapack::game_tags::{EntityTag, entity_id};
use crate::world::falling::{FALLING_SHAPE, FallingBlock};

/// One of them, by its place in its list; good as long as a `Key` is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Passing {
    /// A ghast's, unless a data pack changes `#redirectable_projectile`.
    Fireball(usize),
    Bullet(usize),
    /// A wind charge, or any other of `Entities::thrown` that a data pack
    /// put in the tag.
    Thrown(usize),
    /// In the world's own list ([`crate::world::World::falling_blocks`]).
    Falling(usize),
    /// A dragon of `Entities::wild_dragons`.
    Dragon(usize),
}

/// One of them as it is now.
pub struct Sight {
    pub at: Placement,
    /// `xo`, `yo` and `zo`.
    pub before: DVec3,
    /// The number it was made with, by which a camera follows it.
    pub(super) number: u32,
    /// `EntityType.getKey`'s path.
    pub kind: &'static str,
}

/// `ProjectileUtil.rotateTowardsMovement`'s goal: the yaw and pitch of
/// something flying along `vel`. It looks back the way it came.
fn flight_rotation(vel: DVec3) -> [f64; 2] {
    if vel == DVec3::ZERO {
        return [0.0; 2];
    }
    [vel.z.atan2(vel.x).to_degrees() + 90.0, vel.x.hypot(vel.z).atan2(vel.y).to_degrees() - 90.0]
}

/// A cube's placement, `EntityDimensions`' eye height 0.85 up it.
fn cube(pos: DVec3, size: f64, rotation: [f64; 2]) -> Placement {
    Placement { pos, rotation, aabb: boxed(pos, size, size), eye_height: size * 0.85 }
}

impl Entities {
    /// All of them; `falling` is the world's list.
    pub fn passing<'a>(&'a self, falling: &'a [FallingBlock]) -> impl Iterator<Item = Passing> + 'a {
        // `Projectile.isPickable`: `#redirectable_projectile`, whatever a
        // data pack put in it.
        let tagged = |id, java| entity_id(EntityTag::RedirectableProjectile, id).unwrap_or(java);
        let (large, small) = (tagged("fireball", true), tagged("small_fireball", false));
        let balls = self.fireballs.iter().enumerate().filter(move |(_, f)| if f.is_large() { large } else { small });
        let thrown = self.thrown.iter().enumerate().filter(|(_, t)| t.kind.redirectable());
        balls
            .map(|(i, _)| Passing::Fireball(i))
            .chain((0..self.shulker_bullets.len()).map(Passing::Bullet))
            .chain(thrown.map(|(i, _)| Passing::Thrown(i)))
            .chain((0..falling.len()).map(Passing::Falling))
            .chain((0..self.wild_dragons.dragons.len()).map(Passing::Dragon))
    }

    /// Where one is and how it looks; `None` once it is gone.
    pub fn sight(&self, falling: &[FallingBlock], which: Passing) -> Option<Sight> {
        Some(match which {
            Passing::Fireball(i) => {
                let f = self.fireballs.get(i)?;
                // The game keeps the ball's middle, Java the middle of its
                // underside.
                let down = DVec3::Y * (f.size() / 2.0);
                let kind = if f.is_large() { "fireball" } else { "small_fireball" };
                let at = cube(f.pos - down, f.size(), flight_rotation(f.vel));
                Sight { at, before: f.previous_pos - down, number: f.watch, kind }
            }
            Passing::Bullet(i) => {
                let b = self.shulker_bullets.get(i)?;
                let at = cube(b.pos, super::shulker::BULLET_SIZE, flight_rotation(b.vel));
                Sight { at, before: b.previous_pos, number: b.watch, kind: "shulker_bullet" }
            }
            Passing::Thrown(i) if !self.thrown.get(i)?.kind.is_wind() => {
                let t = &self.thrown[i];
                // `Projectile.updateRotation`: along its flight, as arrows.
                let v = t.vel;
                let rotation = [v.x.atan2(v.z).to_degrees(), v.y.atan2(v.x.hypot(v.z)).to_degrees()];
                // The game keeps its middle.
                let down = DVec3::Y * (t.kind.size() / 2.0);
                let at = cube(t.pos - down, t.kind.size(), rotation);
                Sight { at, before: t.previous_pos - down, number: t.watch, kind: t.kind.java_id() }
            }
            Passing::Thrown(i) => {
                let t = self.thrown.get(i)?;
                // `AbstractWindCharge.makeBoundingBox`: 0.15 lower than
                // where it is, which is also where its eyes are.
                let aabb = boxed(t.pos - DVec3::Y * 0.15, 0.3125, 0.3125);
                let at = Placement { pos: t.pos, rotation: flight_rotation(t.vel), aabb, eye_height: 0.0 };
                Sight { at, before: t.previous_pos, number: t.watch, kind: t.kind.java_id() }
            }
            Passing::Falling(i) => {
                let f = falling.get(i)?;
                let middle = DVec3::new(0.5, 0.0, 0.5);
                let at = cube(f.pos + middle, FALLING_SHAPE.height, [0.0; 2]);
                Sight { at, before: f.previous_pos + middle, number: f.watch, kind: "falling_block" }
            }
            Passing::Dragon(i) => {
                let w = self.wild_dragons.dragons.get(i).filter(|w| w.dragon.health > 0.0)?;
                let at = super::targets::dragon_placement(&w.dragon);
                Sight { at, before: w.dragon.previous_pos, number: w.id, kind: "ender_dragon" }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `atan2(z, x) + 90` and `atan2(horizontal, y) - 90`: a ball flying
    /// east looks west, and one going down looks down.
    #[test]
    fn a_flying_thing_looks_back() {
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        assert!(near(flight_rotation(DVec3::X), [90.0, 0.0]));
        assert!(near(flight_rotation(DVec3::Z * 0.5), [180.0, 0.0]));
        assert!(near(flight_rotation(DVec3::new(1.0, -1.0, 0.0)), [90.0, 45.0]));
        assert_eq!(flight_rotation(DVec3::ZERO), [0.0; 2]);
    }
}
