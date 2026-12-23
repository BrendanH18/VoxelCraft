//! v1.14 leftovers, second review: what commands, water and generation make
//! of the cell above tall dry grass, which held its upper half until v1.14,
//! and what `/clone` makes of a spawner. See
//! `docs/verification/2026-12-23-v1.14-leftovers-looks.md`.
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::biome::Biome;
use voxelcraft::world::biome_plants::{TALL_DRY_GRASS, TALL_DRY_GRASS_TOP};
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::{CHUNK_SIZE, CHUNK_SIZE_I, ChunkData, chunk_of};
use voxelcraft::world::terrain::{Dimension, Generator};

struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    ada: PlayerSession,
}

impl Game {
    /// "Ada" at `feet` in a world whose saved chunks are `saved`, with every
    /// chunk round her loaded.
    fn new(generator: Generator, saved: &[(IVec3, ChunkData)], feet: DVec3) -> Self {
        let saved = saved.iter().map(|(p, d)| (*p, Arc::new(d.clone()))).collect();
        let mut world = World::new_headless(Arc::new(generator), saved, 2);
        let near = |world: &World| {
            let c = chunk_of(feet.floor().as_ivec3());
            (-1..=1).all(|x| (-1..=1).all(|z| world.is_loaded((c + IVec3::new(x, 0, z)) * CHUNK_SIZE_I)))
        };
        for _ in 0..30_000 {
            world.update(feet);
            if near(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(near(&world), "the land loads");
        let ada = PlayerSession::new(PlayerId::HOST, feet);
        Self { world, entities: Entities::new(1), rules: GameRules::default(), ada }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.ada }];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        Server::new(players, Dimension::Overworld, levels, &self.rules, 7).run(0, PermissionLevel::Owners, line)
    }

    /// The feedback of a command that works.
    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }
}

/// In the air over a world of seed 1, an old save's row of tall dry grass,
/// both halves, on sand at y 149.
fn old_save() -> Game {
    let mut chunk = ChunkData::Uniform(Block::AIR);
    let base = IVec3::new(0, 4, 0) * CHUNK_SIZE_I;
    for x in 0..CHUNK_SIZE {
        for z in 0..CHUNK_SIZE {
            chunk.set(x, (149 - base.y) as usize, z, Block::SAND);
        }
        chunk.set(x, (150 - base.y) as usize, 8, TALL_DRY_GRASS);
        chunk.set(x, (151 - base.y) as usize, 8, TALL_DRY_GRASS_TOP);
    }
    Game::new(Generator::new(1), &[(IVec3::new(0, 4, 0), chunk)], DVec3::new(8.5, 155.0, 8.5))
}

/// `TallDryGrassBlock` is one block, so what is above it is air to `/fill`
/// and `/setblock` with `keep`, to a block test and to `/clone masked`.
#[test]
fn commands_find_air_above_tall_dry_grass() {
    let mut g = old_save();
    assert_eq!(g.world.get_block(IVec3::new(5, 150, 8)), Some(TALL_DRY_GRASS));
    assert_eq!(g.ok("execute if block 5 151 8 air"), "Test passed");
    assert_eq!(g.ok("execute if blocks 5 151 8 6 151 8 5 160 8 all"), "Test passed. Count: 2");
    assert_eq!(g.ok("fill 5 151 8 6 151 8 stone keep"), "Successfully filled 2 block(s)");
    assert_eq!(g.ok("setblock 7 151 8 stone keep"), "Changed the block at 7, 151, 8");
    g.ok("setblock 9 160 8 gold_block");
    assert_eq!(g.ok("clone 9 150 8 9 151 8 9 160 8 masked"), "Successfully cloned 1 block(s)");
    assert_eq!(g.world.get_block(IVec3::new(9, 160, 8)), Some(TALL_DRY_GRASS));
    assert_eq!(g.world.get_block(IVec3::new(9, 161, 8)), Some(Block::AIR));
}

/// Water falls on tall dry grass and flows over it.
#[test]
fn water_flows_where_the_upper_half_was() {
    let mut g = old_save();
    // Down onto one, and beside the row.
    g.ok("setblock 5 152 8 water");
    for (x, y, z) in [(20, 150, 7), (20, 150, 6)] {
        g.ok(&format!("setblock {x} {y} {z} stone"));
    }
    g.ok("setblock 20 151 7 water");
    for _ in 0..20 {
        g.world.tick_fluids(1.0);
    }
    let at = |x, y, z| g.world.get_block(IVec3::new(x, y, z)).unwrap();
    assert!(at(5, 151, 8).is_water() && at(5, 150, 8).is_water(), "{:?}", [at(5, 151, 8), at(5, 150, 8)]);
    assert!(at(20, 151, 8).is_water(), "{:?}", at(20, 151, 8));
}

/// World generation still makes the upper half, so that a world's chunks
/// come out as they always did; the world itself never holds it.
#[test]
fn a_generated_desert_has_nothing_above_its_grass() {
    let generator = Generator::new(77);
    let at = generator.nearest_biome(IVec2::new(300, -200), Biome::Desert, 20_000).expect("a desert");
    let feet = IVec3::new(at.x, generator.column(at.x, at.z).height + 1, at.z);
    let g = Game::new(Generator::new(77), &[], feet.as_dvec3());
    let mut upper = 0;
    for i in 0..27 {
        let c = chunk_of(feet) + IVec3::new(i % 3, i / 3 % 3, i / 9) - 1;
        if (0..CHUNK_SIZE_I).all(|y| g.world.get_block(c * CHUNK_SIZE_I + IVec3::Y * y).is_none()) {
            continue;
        }
        let made = generator.generate(c);
        for i in 0..CHUNK_SIZE.pow(3) {
            let l = [i % CHUNK_SIZE, i / CHUNK_SIZE % CHUNK_SIZE, i / CHUNK_SIZE.pow(2)];
            if made.get(l[0], l[1], l[2]) == TALL_DRY_GRASS_TOP {
                upper += 1;
                let p = c * CHUNK_SIZE_I + IVec3::from_array(l.map(|n| n as i32));
                assert_eq!(g.world.get_block(p), Some(Block::AIR), "{p}");
                assert_eq!(g.world.get_block(p - IVec3::Y), Some(TALL_DRY_GRASS), "{p}");
            }
        }
    }
    assert!(upper > 0, "none here");
    assert!(g.world.modified_chunks().is_empty(), "nothing of it is an edit to save");
}

/// `CloneCommands` copies a spawner's block entity whole: the copy makes and
/// shows the same mob, and one of an empty cage empties the cage it lands
/// on.
#[test]
fn a_cloned_spawner_keeps_its_mob() {
    let mut g = old_save();
    g.ok("setblock 5 160 5 spawner");
    g.ok("setblock 7 160 5 spawner");
    let [full, empty] = [5, 7].map(|x| IVec3::new(x, 160, 5));
    assert!(g.world.set_spawner(full, MobKind::Blaze));
    g.ok("clone 5 160 5 7 160 5 5 165 5");
    let copy = |p: IVec3| p + IVec3::Y * 5;
    assert_eq!((g.world.spawner(copy(full)), g.world.spawner(copy(empty))), (Some(MobKind::Blaze), None));
    assert_eq!(g.ok("execute if blocks 5 160 5 7 160 5 5 165 5 all"), "Test passed. Count: 3");
    g.ok("clone 7 160 5 7 160 5 5 165 5");
    assert_eq!(g.world.spawner(copy(full)), None, "an empty cage over it");
    assert!(g.run("execute if blocks 5 160 5 5 160 5 5 165 5 all").feedback.is_empty(), "they differ now");
    g.ok("clone 5 160 5 5 160 5 5 170 5 replace move");
    assert_eq!((g.world.spawner(full), g.world.spawner(full + IVec3::Y * 10)), (None, Some(MobKind::Blaze)));
}
