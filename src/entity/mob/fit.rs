//! v1.14 Track 3: a mob that grows makes room for itself. Java 26.4.1's
//! `Entity.refreshDimensions` nudges a body whose box got bigger out of the
//! blocks it now reaches into (`fudgePositionAfterSizeChange`), so a calf
//! that grows up against a wall doesn't smother in it. A mob with no room
//! near it stays where it is, and may smother, as in Java.

use glam::DVec3;

use super::{Mob, MobKind};
use crate::physics::{self, BlockSource, CollisionContext};

/// `CollisionGetter.findFreePosition`: the place nearest `center`, at most
/// `reach` away from it along each axis, where a box of `size` round it is
/// in no block.
fn free_position<W: BlockSource + ?Sized>(
    world: &W,
    center: DVec3,
    reach: DVec3,
    size: DVec3,
    context: CollisionContext,
) -> Option<DVec3> {
    let (lo, hi) = (center - reach, center + reach);
    // Where the box's middle can't be: each block's boxes, half a body
    // bigger all round.
    let mut taken: Vec<(DVec3, DVec3)> = Vec::new();
    physics::boxes_near_context(world, lo - size, hi + size, Some(context), |a, b| {
        taken.push((a - size * 0.5, b + size * 0.5));
    });
    // The nearest free place has each coordinate of the middle, of a face of
    // the space allowed or of a face of a box in the way.
    let along = |axis: usize| {
        let mut at = vec![center[axis], lo[axis], hi[axis]];
        let faces = taken.iter().flat_map(|(a, b)| [a[axis], b[axis]]);
        at.extend(faces.filter(|v| (lo[axis]..=hi[axis]).contains(v)));
        at.sort_by(f64::total_cmp);
        at.dedup();
        at
    };
    let (xs, ys, zs) = (along(0), along(1), along(2));
    let mut best: Option<(f64, DVec3)> = None;
    for &y in &ys {
        for &z in &zs {
            for &x in &xs {
                let p = DVec3::new(x, y, z);
                let away = p.distance_squared(center);
                if best.is_none_or(|(nearest, _)| away < nearest)
                    && !taken.iter().any(|(a, b)| p.cmpgt(*a).all() && p.cmplt(*b).all())
                {
                    best = Some((away, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

impl Mob {
    /// Once a tick: `Entity.refreshDimensions` for a mob whose box is bigger
    /// than it was. The first tick only takes the size (`firstTick`).
    pub(super) fn settle_size<W: BlockSource + ?Sized>(&mut self, world: &W) {
        let new = self.shape();
        let Some(old) = self.size_was.replace(new) else { return };
        let grew = new.half_width > old.half_width || new.height > old.height;
        // Bodies over four blocks aren't moved, a vex has no use for room,
        // and a rider's place is its vehicle's.
        if !grew || new.half_width > 2.0 || new.height > 4.0 || self.kind == MobKind::Vex || self.riding.is_some() {
            return;
        }
        let center = self.pos + DVec3::Y * (old.height * 0.5);
        let wider = ((new.half_width - old.half_width) * 2.0).max(0.0) + 1.0e-6;
        let taller = (new.height - old.height).max(0.0) + 1.0e-6;
        let context = self.collision_context();
        let place = |height: f64, taller: f64| {
            let width = new.half_width * 2.0;
            free_position(
                world,
                center,
                DVec3::new(wider, taller, wider) * 0.5,
                DVec3::new(width, height, width),
                context,
            )
        };
        if let Some(p) = place(new.height, taller) {
            self.pos = p - DVec3::Y * (new.height * 0.5);
        } else if new.half_width > old.half_width
            && new.height > old.height
            && let Some(p) = place(old.height, 1.0e-6)
        {
            self.pos = p - DVec3::Y * (old.height * 0.5 - 1.0e-6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;
    use glam::IVec3;

    /// A calf at `at` that turns into a cow, and where that leaves it.
    fn grown(world: &Grid, at: DVec3) -> Mob {
        let mut calf = Mob::new(MobKind::Cow, at, 0.0);
        calf.baby = true;
        calf.age = -1;
        calf.settle_size(world);
        assert_eq!(calf.pos, at, "its first size moves nobody");
        (calf.baby, calf.age) = (false, 0);
        calf.settle_size(world);
        calf
    }

    #[test]
    fn a_calf_that_grows_up_in_a_corner_steps_out_of_the_walls() {
        let mut world = Grid::flat(0);
        for y in 0..3 {
            for i in -2..=2 {
                world.set(IVec3::new(-1, y, i), Block::STONE);
                world.set(IVec3::new(i, y, -1), Block::STONE);
            }
        }
        // Against both walls: a calf's box is half as wide as a cow's.
        let half = grown(&Grid::flat(0), DVec3::ZERO).shape().half_width;
        let at = DVec3::new(half * 0.5 + 0.01, 0.0, half * 0.5 + 0.01);
        let cow = grown(&world, at);
        assert!(!physics::overlaps_solid(&world, cow.pos, cow.shape()));
        assert!((cow.pos - DVec3::new(half, 0.0, half)).length() < 1.0e-5, "{}", cow.pos);
        assert!(!crate::world::hazards::in_wall(&world, cow.look_eye(), half * 2.0));
        // In the open it stays where it is.
        let free = grown(&Grid::flat(0), at);
        assert!((free.pos - at).length() < 1.0e-5, "{}", free.pos);
    }

    #[test]
    fn a_calf_under_a_low_roof_grows_into_it() {
        // One block of room: the second try, which ignores the height,
        // leaves it on the floor, and its eyes are in the roof.
        let mut world = Grid::flat(0);
        for x in -3..=3 {
            for z in -3..=3 {
                world.set(IVec3::new(x, 1, z), Block::STONE);
            }
        }
        let cow = grown(&world, DVec3::new(0.5, 0.0, 0.5));
        assert!((cow.pos - DVec3::new(0.5, 0.0, 0.5)).length() < 1.0e-5, "{}", cow.pos);
        assert!(crate::world::hazards::in_wall(&world, cow.look_eye(), 0.9));
    }
}
