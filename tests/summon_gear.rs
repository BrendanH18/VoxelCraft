//! v1.14: `/summon` with NBT makes a mob no spawn has touched
//! (`SummonCommand.createEntity` runs `finalizeSpawn` only without any).
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::equipment::Slot;
use voxelcraft::entity::{Entities, Mob, MobKind, PlayerId};
use voxelcraft::item::Item;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" in an empty sky.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
        };
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        Self { world, entities: Entities::new(1), rules: GameRules::default(), players: vec![("Ada", host)] }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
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

    fn last(&self) -> &Mob {
        self.entities.mobs.last().expect("a mob")
    }
}

/// Coats, horns, strength, gear and age are rolled by the spawn: with NBT
/// each mob is its kind's plain one, whatever the world's random numbers.
#[test]
fn summon_with_nbt_rolls_nothing() {
    let mut g = Game::new();
    let plain = |g: &mut Game, id: &str, check: &dyn Fn(&Mob) -> bool| {
        for i in 0..40 {
            g.ok(&format!("summon {id} ~ ~ ~ {{Tags:[\"t\"]}}"));
            assert!(check(g.last()), "{id}, number {i}");
            g.entities.mobs.clear();
        }
    };
    plain(&mut g, "parrot", &|m| m.animal.as_ref().unwrap().variant == 0);
    plain(&mut g, "rabbit", &|m| m.animal.as_ref().unwrap().variant == 0);
    plain(&mut g, "sheep", &|m| m.wool_color == voxelcraft::color::DyeColor::White);
    plain(&mut g, "goat", &|m| {
        let a = m.animal.as_ref().unwrap();
        a.horns == 2 && !a.screaming
    });
    let mount = |m: &Mob| {
        let s = m.mount.as_ref().unwrap();
        (s.variant, s.marking, m.health, s.max_health, s.speed as f32, s.jump)
    };
    plain(&mut g, "horse", &|m| mount(m) == (0, 0, 53.0, 53.0, 0.225, 0.7));
    plain(&mut g, "llama", &|m| mount(m) == (0, 0, 53.0, 53.0, 0.175, 0.5) && m.mount.as_ref().unwrap().strength == 1);
    for id in ["zombie", "husk", "drowned", "zombie_villager", "skeleton", "stray", "piglin"] {
        plain(&mut g, id, &|m| !m.is_baby() && m.equipment.is_empty() && !m.persistent);
    }
    plain(&mut g, "hoglin", &|m| !m.is_baby());
    plain(&mut g, "slime", &|m| m.size == 1);
    // The NBT still has its say, and an animal still stays.
    g.ok("summon zombie ~ ~ ~ {IsBaby:1b,equipment:{mainhand:{id:\"minecraft:stone_sword\"}}}");
    assert!(g.last().is_baby() && g.last().equipment.get(Slot::MainHand).is_some());
    g.ok("summon cow ~ ~ ~ {Tags:[\"t\"]}");
    assert!(g.last().persistent);
    // Without NBT the spawn's rolls stand.
    g.entities.mobs.clear();
    for _ in 0..40 {
        g.ok("summon parrot ~ ~ ~");
    }
    assert!(g.entities.mobs.iter().any(|m| m.animal.as_ref().unwrap().variant != 0));
    g.ok("summon skeleton ~ ~ ~");
    assert_eq!(g.last().equipment.get(Slot::MainHand).map(|s| s.item), Some(Item::BOW));
}

/// A horse summoned with NBT has Java's 53 health, which its chunk keeps.
#[test]
fn a_horse_of_53_health_is_saved() {
    use voxelcraft::entity::mounts::State;
    let mut g = Game::new();
    g.ok("summon horse ~ ~ ~ {Tags:[\"t\"]}");
    let s = g.last().mount.as_ref().unwrap();
    let kept = State::load(MobKind::Horse, &s.save()).expect("the horse loads");
    assert_eq!((kept.max_health, kept.speed, kept.jump), (s.max_health, s.speed, s.jump));
}
