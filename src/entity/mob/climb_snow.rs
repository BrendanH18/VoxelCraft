//! v1.0 second gap round R12b: the silverfish's and endermite's jump goals
//! on the shared [`selector`](super::selector): `FloatGoal` and
//! `ClimbOnTopOfPowderSnowGoal`, both registered at 1 with `JUMP` (and
//! updated every tick), in that order. Their other goals keep their own
//! scheduling (`entity::silverfish`, [`super::endermite`]).
//!
//! `ClimbOnTopOfPowderSnowGoal.canUse`: the mob was or is in powder snow
//! (`wasInPowderSnow || isInPowderSnow`), is in
//! `#powder_snow_walkable_mobs`, and the cell above its feet is powder snow
//! or has no collision; `tick` jumps (`getJumpControl().jump()`), so a
//! silverfish or endermite buried in powder snow climbs out on top of it,
//! which it can walk on.
use super::selector::{Host, JUMP, Spec, every_tick};
use super::{Mob, MobKind, MobWorld};

const SPECS: [Spec; 2] = [every_tick(1, JUMP), every_tick(1, JUMP)];
const FLOAT: usize = 0;
const CLIMB: usize = 1;

/// Kinds that register `ClimbOnTopOfPowderSnowGoal`.
pub(crate) fn climbs(kind: MobKind) -> bool {
    matches!(kind, MobKind::Silverfish | MobKind::Endermite)
}

struct Jumps<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    rng: &'a mut super::Rng,
}

impl<W: MobWorld + ?Sized> Host for Jumps<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        match goal {
            FLOAT => self.m.float_can_use(self.world),
            _ => self.m.climb_snow_can_use(self.world),
        }
    }
    fn can_continue(&mut self, goal: usize) -> bool {
        self.can_use(goal)
    }
    fn start(&mut self, _goal: usize) {}
    fn stop(&mut self, _goal: usize) {}
    fn tick(&mut self, goal: usize) {
        if goal == FLOAT {
            if self.rng.next_f32() < 0.8 {
                self.m.jump = true;
            }
        } else if goal == CLIMB {
            self.m.jump = true;
        }
    }
}

impl Mob {
    /// `ClimbOnTopOfPowderSnowGoal.canUse`.
    pub(super) fn climb_snow_can_use<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        if !(self.was_in_powder_snow || self.in_powder_snow(world)) || !self.walks_on_powder_snow() {
            return false;
        }
        let above = self.pos.floor().as_ivec3() + glam::IVec3::Y;
        world.block(above) == Some(crate::world::scaffolding::POWDER_SNOW)
            || crate::physics::collision_top(world, above).is_none()
    }

    /// `isInPowderSnow`: the mob's box is in a powder snow block.
    pub(super) fn in_powder_snow<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        crate::physics::touches_block(world, self.pos, self.shape(), |b| b == crate::world::scaffolding::POWDER_SNOW)
    }

    /// One tick of the jump goals (before the mob's other goals, on the
    /// selector's full update `full`), then `wasInPowderSnow` for the next.
    pub(super) fn climb_snow_tick<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut super::Rng) {
        let full = self.goals.full(self.uid);
        let mut sel = self.goals.sel;
        sel.tick(&SPECS, full, &mut Jumps { m: self, world, rng });
        self.goals.sel = sel;
        self.was_in_powder_snow = self.in_powder_snow(world);
    }
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, IVec3};

    use super::*;
    use crate::physics::test_util::Grid;

    /// A silverfish buried in powder snow jumps (its climb goal holds
    /// `JUMP`) while the cell above is powder snow or open; one standing on
    /// top doesn't; a zombie never registers the goal.
    #[test]
    fn silverfish_and_endermites_climb_out_of_powder_snow() {
        let snow = crate::world::scaffolding::POWDER_SNOW;
        let mut world = Grid::flat(0);
        for y in 0..2 {
            world.set(IVec3::new(0, y, 0), snow);
        }
        for kind in [MobKind::Silverfish, MobKind::Endermite] {
            let mut rng = crate::entity::Rng::new(1);
            let mut m = Mob::new(kind, DVec3::new(0.5, 0.0, 0.5), 0.0);
            m.climb_snow_tick(&world, &mut rng);
            assert!(m.goals.sel.running(CLIMB) && m.jump, "{kind:?} buried: climbs");
            assert_eq!(m.goals.sel.holder(JUMP), Some(CLIMB));
            m.jump = false;
            // On top of the snow (feet on the top block's surface).
            m.pos = DVec3::new(0.5, 2.0, 0.5);
            m.was_in_powder_snow = false;
            m.climb_snow_tick(&world, &mut rng);
            m.climb_snow_tick(&world, &mut rng);
            assert!(!m.goals.sel.running(CLIMB) && !m.jump, "{kind:?} on top: no");
        }
        assert!(!climbs(MobKind::Zombie) && climbs(MobKind::Silverfish));
    }
}
