use super::*;
use crate::{
    entity::fox::{Hunt, Prey, Running},
    physics::test_util::Grid,
    world::terrain::Biome,
};

struct Snow(Grid);
impl crate::physics::BlockSource for Snow {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.0.block(p)
    }
}
impl MobWorld for Snow {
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
        Biome::SnowyTaiga
    }
}

fn prey(at: DVec3) -> Prey {
    Prey {
        uid: 77,
        kind: MobKind::Rabbit,
        pos: at,
        vel: DVec3::ZERO,
        eye: 0.4,
        half_width: 0.2,
        height: 0.5,
        hunt: Hunt::Land,
        priority: 4,
        player: None,
        team: None,
    }
}

#[test]
fn village_stroll_uses_the_no_leaves_heightmap_even_on_a_random_retry() {
    use crate::world::{World, lighting::flat_test_world, redstone_order::flags::STRICT};

    let mut world = flat_test_world([glam::IVec2::ZERO], 0);
    // The neighbour has a floor but no upper rows. The first walk across
    // the boundary must retry in a fully loaded column.
    world.insert_chunk(IVec3::X, World::flat_test_chunk(0, 0), true);
    for start_x in [8, 24] {
        let start = IVec3::new(start_x, 1, 16);
        let mut rolls = Rng::new(7);
        let target = if start_x == 8 {
            start + IVec3::X * 10
        } else {
            start + IVec3::new(rolls.next_int(16) as i32 - 8, 0, rolls.next_int(16) as i32 - 8)
        };
        for (roof, y) in [
            (Block::GLASS, 7),
            (Block::LEAVES, 1),
            (Block::LEAVES.with_water(true), 7),
            (Block::WATER, 7),
            (Block::AIR, 1),
        ] {
            assert!(world.edit_exact_flags(target.with_y(6), roof, STRICT));
            let mut fox = Mob::new(MobKind::Fox, start.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), 0.0);
            fox.on_ground = true;
            fox.village_stroll_tick(&world, &mut Rng::new(7), start + IVec3::X * 18);
            assert_eq!(fox.nav.target(), Some(target.with_y(y)), "{start:?} under {roof:?}");
        }
    }
}

#[test]
fn a_pounce_landing_in_snow_faceplants_the_fox_for_forty_ticks() {
    let mut grid = Grid::flat(1);
    grid.set(IVec3::new(0, 1, 0), crate::world::overworld_blocks::snow_layer(1));
    let w = Snow(grid);
    let mut m = Mob::new(MobKind::Fox, DVec3::new(0.5, 1.0, 0.5), 0.0);
    m.on_ground = true;
    m.vel = DVec3::new(0.0, -1.0, 0.0);
    m.look.pitch = 20.0;
    let s = m.fox.as_mut().unwrap();
    s.target = Some(prey(DVec3::new(8.5, 1.0, 0.5)));
    s.running = Some(Running::Pounce);
    s.pouncing = true;
    let mut events = Vec::new();
    m.pounce_tick(&w, &mut events);
    let s = m.fox.as_mut().unwrap();
    assert!(s.faceplanted && s.target.is_none());
    assert_eq!(m.look.pitch, 60.0);
    // R11e: on the shared selector, `FaceplantGoal` (1) holds it for
    // `adjustedTickDelay(40)` full updates, then its `stop` ends the
    // faceplant.
    s.running = None;
    s.pouncing = false;
    let ctx = Ctx::overworld(Vec::new(), 1.0);
    let mut rng = Rng::new(9);
    let mut planted = 0;
    for _ in 0..60 {
        m.run_goals(&w, &ctx, &mut rng);
        if m.fox.as_ref().unwrap().faceplanted {
            planted += 1;
            assert_eq!(
                m.goals.sel.holder(selector::MOVE),
                super::registered::index_of(MobKind::Fox, S::Own(FACEPLANT))
            );
        }
    }
    assert!((38..=42).contains(&planted), "{planted}");
    let s = m.fox.as_ref().unwrap();
    assert!(!s.faceplanted && s.running.is_none());
}

#[test]
fn the_path_to_prey_must_be_clear_to_pounce() {
    let w = Snow(Grid::flat(1));
    assert!(path_clear(&w, DVec3::new(0.5, 1.0, 0.5), DVec3::new(4.5, 1.0, 0.5)));
    let mut grid = Grid::flat(1);
    grid.set(IVec3::new(2, 2, 0), Block::STONE);
    let w = Snow(grid);
    assert!(!path_clear(&w, DVec3::new(0.5, 1.0, 0.5), DVec3::new(4.5, 1.0, 0.5)));
}

#[test]
fn a_crouching_fox_keeps_its_pitch_and_skips_its_player_look() {
    let mut m = Mob::new(MobKind::Fox, DVec3::new(0.5, 1.0, 0.5), 0.0);
    m.look_tick();
    m.look.pitch = 20.0;
    m.fox.as_mut().unwrap().crouching = true;
    m.look_tick();
    assert_eq!(m.look.pitch, 20.0, "`resetXRotOnTick` is false while crouching");
    m.fox.as_mut().unwrap().crouching = false;
    m.look_tick();
    assert_eq!(m.look.pitch, 0.0);
    m.fox.as_mut().unwrap().interested = true;
    assert!(m.fox_busy());
}
