//! v1.14 Track 3: a mob that grows makes room for itself. Java 26.4.1's
//! `Entity.refreshDimensions` nudges a body whose box got bigger out of the
//! blocks it now reaches into (`fudgePositionAfterSizeChange`), so a calf
//! that grows up against a wall doesn't smother in it. A mob with no room
//! near it stays where it is, and may smother, as in Java.

use glam::DVec3;

use super::{Mob, MobKind};
use crate::physics::{self, BlockSource, CollisionContext, Shape};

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

/// `LivingEntity.dismountVehicle` off a vehicle that is gone: the place
/// nearest `feet`, at most half the body away along each axis, where a body
/// of `shape` is in no block; `feet` where there is none.
pub(in crate::entity) fn step_clear<W: BlockSource + ?Sized>(
    world: &W,
    feet: DVec3,
    shape: Shape,
    context: CollisionContext,
) -> DVec3 {
    if !physics::overlaps_solid_context(world, feet, shape, Some(context)) {
        return feet;
    }
    let (width, half) = (shape.half_width * 2.0, DVec3::Y * (shape.height * 0.5));
    let size = DVec3::new(width, shape.height, width);
    free_position(world, feet + half, size * 0.5, size, context).map_or(feet, |p| p - half)
}

impl Mob {
    /// Once a tick, before anything moves it: `Entity.refreshDimensions` for
    /// a mob whose box is bigger than it was. Java does this the moment the
    /// size changes; a body the crowd has pushed since would be too deep in
    /// a wall to step out. The first tick only takes the size (`firstTick`).
    pub(super) fn settle_size<W: BlockSource + ?Sized>(&mut self, world: &W) {
        let new = self.shape();
        let old = self.size_was.replace(new).unwrap_or(new);
        // A rider's place is its vehicle's. Bodies over four blocks aren't
        // moved, and a vex has no use for room.
        if self.riding.is_some() {
            self.unsettled = true;
            return;
        }
        let unsettled = std::mem::take(&mut self.unsettled);
        if new.half_width > 2.0 || new.height > 4.0 || self.kind == MobKind::Vex {
            return;
        }
        if unsettled {
            self.pos = step_clear(world, self.pos, new, self.collision_context());
        } else if new.half_width > old.half_width || new.height > old.height {
            self.make_room(world, old);
        }
    }

    /// For a mob from a save: before v1.14 one that grew up against a wall
    /// stayed in it, where it would smother now. Its next tick frees it.
    pub(in crate::entity) fn free_itself_after_loading(&mut self) {
        self.unsettled = true;
    }

    /// `Entity.fudgePositionAfterSizeChange`: moves a body that was `old` to
    /// the nearest place its box now fits. False leaves it where it is.
    pub(in crate::entity) fn make_room<W: BlockSource + ?Sized>(&mut self, world: &W, old: Shape) -> bool {
        let new = self.shape();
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
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Ctx, Entities, PlayerId, Target};
    use crate::physics::test_util::Grid;
    use crate::simulation::{TICK_SECONDS, lighting::SpawnLight};
    use crate::world::{block::Block, terrain::Dimension};
    use glam::IVec3;

    /// A day in the Overworld, with its one player out of everybody's way.
    fn day() -> Ctx {
        Ctx {
            spawn_light: SpawnLight::DAY,
            players: vec![Target::new(PlayerId::HOST, DVec3::new(-20.0, 0.0, 20.0), false)],
            daylight: 1.0,
            raining: false,
            spawning: false,
            dimension: Dimension::Overworld,
        }
    }

    /// Nobody was hurt, and nobody is in a wall.
    fn unharmed(world: &Grid, yard: &Entities) {
        for m in &yard.mobs {
            assert_eq!(m.health, m.max_health(), "{:?} at {}", m.kind, m.pos);
            assert!(!physics::overlaps_solid(world, m.pos, m.shape()), "{:?} at {}", m.kind, m.pos);
        }
    }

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

    /// A 3x3 pen of walls two high with twenty animals in it, seven of them
    /// about to grow up, as a farm leaves them.
    fn crowded_pen(kind: MobKind) {
        let mut world = Grid::flat(0);
        for y in 0..2 {
            for i in -1..=3 {
                for (x, z) in [(-1, i), (3, i), (i, -1), (i, 3)] {
                    world.set(IVec3::new(x, y, z), Block::STONE);
                }
            }
        }
        let mut pen = Entities::new(5);
        let half = kind.shape().half_width;
        let along = |n: usize| 0.05 + half + (2.9 - 2.0 * half) * n as f64 / 4.0;
        for i in 0..20 {
            pen.spawn(kind, DVec3::new(along(i % 5), 0.0, along(i / 5)));
            if i % 3 == 0 {
                let young = pen.mobs.last_mut().unwrap();
                (young.baby, young.age) = (true, -40);
            }
        }
        for _ in 0..300 {
            pen.update(TICK_SECONDS, &world, &day());
        }
        assert_eq!(pen.mobs.len(), 20, "{kind:?}");
        assert!(pen.mobs.iter().all(|m| !m.baby));
        unharmed(&world, &pen);
    }

    #[test]
    fn nobody_smothers_growing_up_in_a_crowded_pen() {
        // Java refreshes the box the moment the age reaches 0
        // (`AgeableMob.onSyncedDataUpdated`), before the crowd can shove a
        // body that already reaches into the wall any further in.
        for kind in [MobKind::Cow, MobKind::Pig, MobKind::Sheep, MobKind::Chicken, MobKind::Villager, MobKind::Horse] {
            crowded_pen(kind);
        }
    }

    #[test]
    fn chicks_hatch_clear_of_the_wall_the_egg_broke_on() {
        // `ThrownEgg.onHit`: a chick that hatches takes the nearest place it
        // fits (`fudgePositionAfterSizeChange` from no size at all).
        let mut world = Grid::flat(0);
        for y in 0..6 {
            for z in -2..=42 {
                world.set(IVec3::new(5, y, z), Block::STONE);
            }
        }
        let mut yard = Entities::new(11);
        for i in 0..160 {
            let from = DVec3::new(2.0 + f64::from(i % 7) * 0.05, 3.0, f64::from(i % 40) + 0.5);
            yard.throw_projectile(crate::item::Item::EGG, PlayerId::HOST, from, DVec3::X, DVec3::ZERO);
            yard.update(TICK_SECONDS, &world, &day());
        }
        for _ in 0..60 {
            yard.update(TICK_SECONDS, &world, &day());
        }
        assert!(yard.mobs.len() > 8, "about one egg in eight hatches: {}", yard.mobs.len());
        unharmed(&world, &yard);
    }

    #[test]
    fn an_old_farms_animals_step_out_of_its_walls() {
        // Before v1.14 a body that grew against a wall stayed in it, and
        // took no harm. A save has them there.
        let mut world = Grid::flat(0);
        for y in 0..2 {
            for i in -3..=3 {
                world.set(IVec3::new(-1, y, i), Block::STONE);
            }
        }
        let mut farm = Entities::new(3);
        for (kind, z) in [(MobKind::Cow, -1.5), (MobKind::Pig, 0.5)] {
            let deep = kind.shape().half_width * 0.4;
            let record = crate::entity::nether::save_mob(&Mob::new(kind, DVec3::new(deep, 0.0, z), 0.0));
            farm.mobs.push(crate::entity::nether::load_mob(&record).unwrap());
        }
        // Villagers have a record of their own.
        let mut village = Entities::new(3);
        village.spawn(MobKind::Villager, DVec3::new(0.12, 0.0, 2.5));
        farm.load_villagers(&village.villagers_to_string());
        for _ in 0..60 {
            farm.update(TICK_SECONDS, &world, &day());
        }
        assert_eq!(farm.mobs.len(), 3);
        unharmed(&world, &farm);
    }
}
