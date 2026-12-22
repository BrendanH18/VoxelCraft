//! The ocelot's `travelInAir` (R11c: its goals run on the shared selector,
//! [`super::feline`]).
use super::*;
impl Mob {
    pub(super) fn ocelot_land_tick<W: MobWorld + ?Sized>(&mut self, w: &W, wish: Option<DVec3>, speed: f64) {
        let mut dm = self.vel * 0.05;
        for v in [&mut dm.x, &mut dm.y, &mut dm.z] {
            if v.abs() < 0.003 {
                *v = 0.0;
            }
        }
        let input = if let Some(dir) = wish.filter(|_| self.alive()) {
            let target = dir.z.atan2(dir.x) as f32;
            self.yaw = turn_toward(self.yaw, target, std::f32::consts::FRAC_PI_2);
            self.move_ctl.cur =
                crate::entity::path::java_speed(speed) * self.effects.speed_factor() * self.speed_ratio();
            // v1.2 Track 3: `MoveControl` sets `zza` after `applyInput`'s
            // 0.98, so the input is the speed itself.
            DVec3::Z * self.move_ctl.cur
        } else {
            self.move_ctl.cur = 0.0;
            DVec3::ZERO
        };
        self.travel_in_air(w, &mut dm, input);
        self.vel = dm * 20.0;
        // No fall damage: ocelots are in Java's `fall_damage_immune` tag.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        physics::{BlockSource, test_util::Grid},
        world::{block::Block, terrain::Biome},
    };
    struct Flat(Grid);
    impl BlockSource for Flat {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }
    impl MobWorld for Flat {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(0)
        }
        fn biome(&self, _: i32, _: i32) -> Biome {
            Biome::Forest
        }
    }
    #[test]
    fn ocelots_take_no_fall_damage() {
        let w = Flat(Grid::flat(1));
        let mut m = Mob::new(MobKind::Ocelot, DVec3::new(0.5, 30.0, 0.5), 0.0);
        for _ in 0..200 {
            m.ocelot_land_tick(&w, None, 0.0);
        }
        assert!(m.on_ground && m.pos.y < 2.0, "landed at {}", m.pos.y);
        assert_eq!(m.health, MobKind::Ocelot.max_health());
    }
    #[test]
    fn pandas_and_ocelots_walk_at_java_speed_squared() {
        let w = Flat(Grid::flat(1));
        let mut rng = Rng::new(74);
        for kind in [MobKind::Panda, MobKind::Ocelot] {
            for modifier in [0.6, 0.8, 1.0, 1.25, 1.33] {
                let mut m = Mob::new(kind, DVec3::new(0.5, 1.0, 0.5), 0.0);
                m.on_ground = true;
                let speed = m.goal_speed(modifier);
                let mut actual = 0.0;
                for _ in 0..160 {
                    let from = m.pos.x;
                    if kind == MobKind::Panda {
                        m.panda_land_tick(&w, Some(DVec3::X), speed, &mut rng);
                    } else {
                        m.ocelot_land_tick(&w, Some(DVec3::X), speed);
                    }
                    actual = (m.pos.x - from) * 20.0;
                }
                // v1.2 Track 3: no 0.98 on the move control's fresh input.
                assert!((actual - speed).abs() < 1e-6, "{kind:?} modifier {modifier}: {actual} vs {speed}");
            }
        }
    }
}
