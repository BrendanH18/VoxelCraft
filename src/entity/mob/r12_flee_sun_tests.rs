//! v1.0 second gap round R12: `AbstractSkeleton`'s `FleeSunGoal` (3) and
//! the spider's `LeapAtTargetGoal` (3).
use glam::{DVec3, IVec3};

use super::goals::{self, Goal as G};
use super::{Ai, Mob, MobKind};
use crate::entity::{Ctx, MobWorld, Rng};
use crate::physics::BlockSource;
use crate::world::block::Block;

/// Flat ground at y 10 with a leaf roof at y 12 over x 3..=8, z −3..=3:
/// covered (no sky) but bright beneath, as under a tree.
struct Shade;
impl Shade {
    fn roofed(p: IVec3) -> bool {
        (3..=8).contains(&p.x) && (-3..=3).contains(&p.z) && p.y < 12
    }
}
impl BlockSource for Shade {
    fn block(&self, p: IVec3) -> Option<Block> {
        Some(if p.y < 10 { Block::STONE } else { Block::AIR })
    }
}
impl MobWorld for Shade {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        Some(if Self::roofed(IVec3::new(x, 0, z)) { 12 } else { 9 })
    }
    fn exposed(&self, p: IVec3) -> bool {
        p.y >= 10 && !Self::roofed(p)
    }
    fn sky_light_level(&self, p: IVec3) -> Option<u8> {
        // Bright under the leaves, dark in the ground.
        Some(if p.y < 10 {
            0
        } else if Self::roofed(p) {
            14
        } else {
            15
        })
    }
}

fn day() -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players: Vec::new(),
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    }
}

#[test]
fn a_burning_skeleton_walks_into_the_shade() {
    assert_eq!(goals::table(MobKind::Skeleton)[0].goal, G::FleeSun);
    assert_eq!(goals::table(MobKind::Skeleton)[0].priority, 3);
    let ctx = day();
    let mut rng = Rng::new(9);
    let mut m = Mob::new(MobKind::Skeleton, DVec3::new(0.5, 10.0, 0.5), 0.0);
    // On the ground: `canUpdatePath`.
    m.on_ground = true;
    // Not burning: nothing to flee.
    for _ in 0..40 {
        m.run_goals(&Shade, &ctx, &mut rng);
    }
    assert_ne!(m.goals.running, Some(0));
    m.ignite(8.0);
    let mut fled = false;
    for _ in 0..200 {
        m.run_goals(&Shade, &ctx, &mut rng);
        if m.goals.running == Some(0) {
            fled = true;
            let hide = m.goals.hide.expect("its wanted spot");
            assert!(Shade::roofed(hide.floor().as_ivec3()), "{hide}");
            assert!(!m.nav.is_done());
            break;
        }
    }
    assert!(fled, "the goal started");
    // A helmet keeps the sun off: no flight.
    let mut helmeted = Mob::new(MobKind::Skeleton, DVec3::new(0.5, 10.0, 0.5), 0.0);
    helmeted.equipment.set(
        crate::entity::equipment::Slot::Head,
        Some(crate::inventory::Stack::new(
            crate::item::Item::armor(crate::item::ArmorPiece::Helmet, crate::item::ArmorMaterial::Iron),
            1,
        )),
    );
    helmeted.ignite(8.0);
    // So does chasing a target, or night.
    let mut chasing = Mob::new(MobKind::Skeleton, DVec3::new(0.5, 10.0, 0.5), 0.0);
    chasing.ai = Ai::Chase;
    chasing.ignite(8.0);
    let mut night = Mob::new(MobKind::Skeleton, DVec3::new(0.5, 10.0, 0.5), 0.0);
    night.ignite(8.0);
    let dark = Ctx { daylight: 0.0, ..day() };
    for _ in 0..200 {
        helmeted.run_goals(&Shade, &ctx, &mut rng);
        chasing.run_goals(&Shade, &ctx, &mut rng);
        night.run_goals(&Shade, &dark, &mut rng);
    }
    assert!(helmeted.goals.hide.is_none() && chasing.goals.hide.is_none() && night.goals.hide.is_none());
}
