//! `VillageSiege` over a small flat village: when it is rolled, whom it
//! comes for, where its zombies appear and what ends it.
use super::*;
use crate::entity::{PlayerId, Target};
use crate::physics::BlockSource;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::block::Block;

const FLOOR: i32 = 64;

struct Village {
    grid: Grid,
    beds: Vec<IVec3>,
    biome: Biome,
    torchlight: u8,
}

impl BlockSource for Village {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.grid.block(p)
    }
}

impl MobWorld for Village {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(FLOOR - 1)
    }
    fn world_surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(FLOOR - 1)
    }
    fn exposed(&self, p: IVec3) -> bool {
        p.y >= FLOOR
    }
    fn block_light(&self, _: IVec3) -> u8 {
        self.torchlight
    }
    fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
        self.beds.iter().for_each(|&p| visit(p, Block::BED_HEAD));
    }
    fn biome(&self, _: i32, _: i32) -> Biome {
        self.biome
    }
    fn cave_biome(&self, _: IVec3) -> Biome {
        self.biome
    }
}

/// Four villagers' claimed beds round the origin.
fn village(e: &mut Entities) -> Village {
    let mut w = Village { grid: Grid::flat(FLOOR), beds: Vec::new(), biome: Biome::Plains, torchlight: 0 };
    for (x, z) in [(-6, -6), (6, -6), (-6, 6), (6, 6)] {
        let bed = IVec3::new(x, FLOOR, z);
        w.grid.set(bed, Block::BED_HEAD);
        w.beds.push(bed);
        e.spawn(MobKind::Villager, bed.as_dvec3());
        e.mobs.last_mut().unwrap().villager.as_mut().unwrap().home = Some(bed);
    }
    w
}

fn night(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: SpawnLight::NIGHT,
        players,
        daylight: 0.0,
        spawning: true,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn someone(pos: DVec3) -> Target {
    Target::new(PlayerId::HOST, pos, true)
}

fn at_home() -> Vec<Target> {
    vec![someone(DVec3::new(0.5, 64.0, 0.5))]
}

fn zombies(e: &Entities) -> usize {
    e.mobs.iter().filter(|m| m.kind == MobKind::Zombie).count()
}

/// `ticks` siege ticks from `clock`, returning the clock after them.
fn run(e: &mut Entities, w: &Village, c: &Ctx, clock: i64, ticks: i64) -> i64 {
    (clock..clock + ticks).for_each(|t| e.siege_tick(w, c, t, true));
    clock + ticks
}

#[test]
fn one_night_in_ten_is_picked_at_tick_18000() {
    let mut e = Entities::new(5);
    let w = village(&mut e);
    let away = night(Vec::new());
    let mut picked = 0;
    for day in 0..2000 {
        let midnight = day * 24_000 + ROLL_AT;
        run(&mut e, &w, &away, midnight - 5, 5);
        let before = e.siege.tonight();
        run(&mut e, &w, &away, midnight, 1);
        picked += i32::from(e.siege.tonight());
        assert!(!before, "each day ends the last siege");
        // The rest of the night rolls no more.
        let now = e.siege.tonight();
        run(&mut e, &w, &away, midnight + 1, 50);
        assert_eq!(e.siege.tonight(), now);
        let mut day_light = night(Vec::new());
        day_light.spawn_light = SpawnLight::DAY;
        e.siege_tick(&w, &day_light, (day + 1) * 24_000 + 6000, true);
    }
    assert!((150..=250).contains(&picked), "{picked} nights of 2000");
}

/// Java's clocks tick before its levels, so a clock set to 18000 is past it
/// when the siege looks; one that stands there rolls every tick.
#[test]
fn setting_the_clock_to_midnight_does_not_roll_but_a_stopped_clock_there_does() {
    let mut e = Entities::new(5);
    let w = village(&mut e);
    let away = night(Vec::new());
    for _ in 0..200 {
        e.siege_tick(&w, &away, 15_000, true);
        e.siege_tick(&w, &away, ROLL_AT, true);
        assert!(!e.siege.tonight());
    }
    let picked = (0..500).filter(|_| {
        e.siege_tick(&w, &away, ROLL_AT, true);
        e.siege.tonight()
    });
    assert!((20..=90).contains(&picked.count()));
}

#[test]
fn twenty_tries_at_a_zombie_every_third_tick_come_from_one_side() {
    let mut e = Entities::new(8);
    let w = village(&mut e);
    let c = night(at_home());
    e.siege.begin();
    // The first zombie comes on the tick the siege gathers.
    let mut clock = run(&mut e, &w, &c, 19_000, 1);
    assert_eq!(e.siege.zombies_left, ZOMBIES - 1);
    let spot = e.siege.spot;
    let away = (spot - IVec3::new(0, 64, 0)).as_dvec3();
    assert!((away.length() - 32.0).abs() < 1.5 && spot.y == 64, "{spot}");
    clock = run(&mut e, &w, &c, clock, 2);
    assert_eq!(e.siege.zombies_left, ZOMBIES - 1);
    clock = run(&mut e, &w, &c, clock, 1);
    assert_eq!(e.siege.zombies_left, ZOMBIES - 2);
    // 20 tries take 3 ticks each, and one more ends the siege.
    clock = run(&mut e, &w, &c, clock, 3 * 18 + 2);
    assert!(e.siege.tonight() && e.siege.zombies_left == 0);
    clock = run(&mut e, &w, &c, clock, 1);
    assert!(!e.siege.tonight());
    let came = zombies(&e);
    assert!((10..=20).contains(&came), "{came} zombies");
    for m in e.mobs.iter().filter(|m| m.kind == MobKind::Zombie) {
        assert_eq!(m.pos.y, 64.0, "on the ground");
        let off = m.pos.floor().as_ivec3() - spot;
        assert!((-8..8).contains(&off.x) && (-8..8).contains(&off.z), "round the spot: {off}");
        assert!(!m.persistent, "they despawn like any zombie");
    }
    // One siege a night.
    run(&mut e, &w, &c, clock, 200);
    assert_eq!(zombies(&e), came);
}

#[test]
fn it_waits_for_a_player_in_a_village_that_is_not_in_mushroom_fields() {
    let mut e = Entities::new(8);
    let mut w = village(&mut e);
    e.siege.begin();
    let far = night(vec![someone(DVec3::new(200.5, 64.0, 0.5))]);
    let mut clock = run(&mut e, &w, &far, 19_000, 100);
    let mut watching = night(at_home());
    watching.players[0].spectator = true;
    clock = run(&mut e, &w, &watching, clock, 100);
    w.biome = Biome::MushroomFields;
    clock = run(&mut e, &w, &night(at_home()), clock, 100);
    assert!(e.siege.tonight() && zombies(&e) == 0, "still to come");
    w.biome = Biome::Plains;
    run(&mut e, &w, &night(at_home()), clock, 61);
    assert!(zombies(&e) > 0);
}

#[test]
fn daylight_peaceful_and_light_keep_zombies_away() {
    let mut e = Entities::new(8);
    let mut w = village(&mut e);
    let c = night(at_home());
    // Every place lit: the siege gathers and finds none.
    w.torchlight = 1;
    e.siege.begin();
    run(&mut e, &w, &c, 19_000, 100);
    assert_eq!((zombies(&e), e.siege.tonight()), (0, false));
    w.torchlight = 0;
    // The next night's needs a new spot, and stops with the monsters.
    let mut day = night(at_home());
    day.spawn_light = SpawnLight::DAY;
    e.siege_tick(&w, &day, 24_000, true);
    e.siege.begin();
    run(&mut e, &w, &c, 43_000, 10);
    let came = zombies(&e);
    assert!(came > 0);
    e.siege_tick(&w, &c, 43_010, false);
    run(&mut e, &w, &c, 43_011, 100);
    assert_eq!((zombies(&e), e.siege.tonight()), (came, false));
    // No other dimension has the spawner.
    let mut nether = night(at_home());
    nether.dimension = Dimension::Nether;
    e.siege.begin();
    run(&mut e, &w, &nether, 43_200, 100);
    assert_eq!(zombies(&e), came);
}
