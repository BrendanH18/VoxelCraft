//! `ClimbOnTopOfPowderSnowGoal`, which the silverfish's and endermite's
//! hostile tables ([`super::hostile`]) and the foxes and rabbits share.
//!
//! `ClimbOnTopOfPowderSnowGoal.canUse`: the mob was or is in powder snow
//! (`wasInPowderSnow || isInPowderSnow`), is in
//! `#powder_snow_walkable_mobs`, and the cell above its feet is powder snow
//! or has no collision; `tick` jumps (`getJumpControl().jump()`), so a
//! silverfish or endermite buried in powder snow climbs out on top of it,
//! which it can walk on.
use super::{Mob, MobKind, MobWorld};

/// Kinds that register `ClimbOnTopOfPowderSnowGoal`.
pub(crate) fn climbs(kind: MobKind) -> bool {
    matches!(kind, MobKind::Silverfish | MobKind::Endermite)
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
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, IVec3};

    use super::*;
    use crate::physics::test_util::Grid;

    /// A silverfish or endermite buried in powder snow climbs out on top of
    /// it; its goal is over once it stands there. A zombie has no such goal.
    #[test]
    fn silverfish_and_endermites_climb_out_of_powder_snow() {
        let snow = crate::world::scaffolding::POWDER_SNOW;
        let mut world = Grid::flat(0);
        for y in 0..2 {
            world.set(IVec3::new(0, y, 0), snow);
        }
        for kind in [MobKind::Silverfish, MobKind::Endermite] {
            let mut m = Mob::new(kind, DVec3::new(0.5, 0.0, 0.5), 0.0);
            assert!(m.climb_snow_can_use(&world), "{kind:?} buried: climbs");
            // On top of the snow (feet on the top block's surface).
            m.pos = DVec3::new(0.5, 2.0, 0.5);
            assert!(!m.climb_snow_can_use(&world), "{kind:?} on top: no");
            let mut e = crate::entity::Entities::new(1);
            e.spawn(kind, DVec3::new(0.5, 0.0, 0.5));
            let ctx = crate::entity::Ctx {
                players: Vec::new(),
                daylight: 0.0,
                spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
                spawning: false,
                raining: false,
                dimension: crate::world::terrain::Dimension::Overworld,
            };
            let out = (0..200).any(|_| {
                e.update(0.05, &world, &ctx);
                e.mobs[0].pos.y >= 2.0
            });
            assert!(out, "{kind:?} got out: {:?}", e.mobs[0].pos);
        }
        assert!(!climbs(MobKind::Zombie) && climbs(MobKind::Silverfish));
    }
}
