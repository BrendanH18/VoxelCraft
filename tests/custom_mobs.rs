//! v1.13 Track 3: custom mobs through what players and servers use: spawn
//! eggs by hand and from a dispenser, `/summon` and the entity commands, a
//! data pack's loot tables and biome tags, and a bucket. The definitions'
//! checks, the overlay and natural spawning are unit tests in `mods::mobs`
//! and `entity::custom`; a real server with a guest is in
//! `app::lan::appearance_tests`. See
//! `docs/verification/2026-12-22-v1.13-track-3-custom-mobs.md`.
use std::sync::{Arc, OnceLock};

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::content::spawn_egg::{self, Spawns};
use voxelcraft::entity::category::MobCategory;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::{Inventory, Stack};
use voxelcraft::item::Item;
use voxelcraft::mods::mobs::{self, Definition, eggs, spawning};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::simulation::difficulty::Difficulty;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::{World, redstone_blocks as r};

mod common;

/// Stands in for the item Track 1 registers for the ember wolf's egg, and
/// the ghoul's.
const WOLF_EGG: Item = Item::STICK;
const GHOUL_EGG: Item = Item::BONE;

/// The mods of this process, registered once as at launch.
fn embers() -> [&'static Definition; 3] {
    static ONCE: OnceLock<[&'static Definition; 3]> = OnceLock::new();
    *ONCE.get_or_init(|| {
        let mods = [
            (
                "ember_wolf",
                r##"{"name": "Ember Wolf", "base": "minecraft:wolf", "health": 30, "attack": 6,
                    "loot_table": "embers:entities/ember_wolf", "egg": {"tab": "spawn_eggs"},
                    "spawn": {"biomes": ["#embers:hot"], "weight": 5}}"##,
            ),
            (
                "ghoul",
                r##"{"name": "Ghoul", "base": "zombie", "speed": 0.3, "egg": {"tab": "spawn_eggs"},
                    "spawn": {"biomes": ["#minecraft:is_nether"], "weight": 8, "group": [1, 3]}}"##,
            ),
            ("koi", r#"{"name": "Koi", "base": "cod", "loot_table": "embers:nowhere"}"#),
        ];
        let defs = mods.map(|(name, json)| mobs::register("embers", name, json).unwrap());
        assert_eq!(
            eggs::wanted().iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["embers:ember_wolf_spawn_egg", "embers:ghoul_spawn_egg"]
        );
        assert!(eggs::connect("embers:ember_wolf", WOLF_EGG) && eggs::connect("embers:ghoul", GHOUL_EGG));
        defs
    })
}

/// The block the player looks at, level with the eye, along +x.
const WALL: IVec3 = IVec3::new(7, 146, 4);

fn scene(egg: Item) -> (World, PlayerSession, Entities) {
    embers();
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    for x in 3..10 {
        world.set_block(IVec3::new(x, 144, 4), Block::STONE);
    }
    world.set_block(WALL, Block::STONE);
    let mut session = PlayerSession::new(PlayerId(6), DVec3::new(4.5, 145., 4.5));
    session.player.on_ground = true;
    session.inventory.slots[0] = Some(Stack::new(egg, 3));
    (world, session, Entities::new(7))
}

fn use_egg(s: &mut PlayerSession, w: &mut World, e: &mut Entities) -> Result<Option<Used>, &'static str> {
    s.use_held(0, w, e, &UseContext { sneaking: false, others: &[], spare_block: false }).map(|u| u.map(|u| u.used))
}

fn count(s: &PlayerSession) -> u8 {
    s.inventory.get(0).map_or(0, |s| s.count)
}

#[test]
fn a_player_uses_the_egg() {
    let [wolf, ..] = embers();
    let (mut w, mut s, mut e) = scene(WOLF_EGG);
    assert_eq!(spawn_egg::spawns(WOLF_EGG), Some(Spawns::Custom(wolf)));
    let used = use_egg(&mut s, &mut w, &mut e).unwrap();
    let m = &e.mobs[0];
    assert_eq!(used, Some(Used::SpawnedMob { at: m.pos }));
    assert_eq!((m.kind, m.custom_id(), m.health), (MobKind::Wolf, Some("embers:ember_wolf"), 30.0));
    assert_eq!((m.pos, count(&s)), (DVec3::new(6.5, 146.0, 4.5), 2), "where the base's egg puts it, and one used");

    // On its own mob it makes a baby of it, and the wolf's egg doesn't.
    let (mut w, mut s, mut e) = scene(WOLF_EGG);
    e.spawn_custom(wolf, DVec3::new(6.0, 146.0, 4.5));
    assert_eq!(use_egg(&mut s, &mut w, &mut e), Ok(Some(Used::Mob)));
    assert!(e.mobs[1].baby);
    assert_eq!(e.mobs[1].custom_id(), Some("embers:ember_wolf"));
    s.inventory.slots[0] = Some(Stack::new(spawn_egg::egg(MobKind::Wolf).unwrap(), 3));
    assert_eq!(use_egg(&mut s, &mut w, &mut e), Ok(None));
    // Nor its egg on a wolf.
    let (mut w, mut s, mut e) = scene(WOLF_EGG);
    e.spawn(MobKind::Wolf, DVec3::new(6.0, 146.0, 4.5));
    assert_eq!(use_egg(&mut s, &mut w, &mut e), Ok(None));
    assert_eq!((e.mobs.len(), count(&s)), (1, 3));

    // Peaceful refuses what it refuses the base.
    let (mut w, mut s, mut e) = scene(GHOUL_EGG);
    e.difficulty = Difficulty::Peaceful;
    assert!(use_egg(&mut s, &mut w, &mut e).is_err());
    assert!(e.mobs.is_empty() && count(&s) == 3);

    // A spawner holds the game's own mobs: the egg spawns in front of it.
    let (mut w, mut s, mut e) = scene(GHOUL_EGG);
    w.set_block(WALL, Block::SPAWNER);
    let before = w.spawner(WALL);
    assert!(matches!(use_egg(&mut s, &mut w, &mut e), Ok(Some(Used::SpawnedMob { .. }))));
    assert_eq!((w.spawner(WALL), e.mobs[0].custom_id()), (before, Some("embers:ghoul")));
}

#[test]
fn a_dispenser_fires_the_egg() {
    embers();
    let at = IVec3::new(4, 145, 8);
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            w.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
    }
    for x in 0..12 {
        for z in 0..16 {
            w.set_block(IVec3::new(x, 144, z), Block::STONE);
        }
    }
    let mut e = Entities::new(1);
    w.set_block(at, r::dispenser(2, false));
    w.chest_mut(at).unwrap().slots[0] = Some(Stack::new(GHOUL_EGG, 2));
    w.set_block(at - IVec3::Z, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
        w.tick_automation_entities_with(&mut e, &mut []);
    }
    assert_eq!(e.mobs.len(), 1);
    assert_eq!((e.mobs[0].kind, e.mobs[0].custom_id()), (MobKind::Zombie, Some("embers:ghoul")));
    assert_eq!(e.mobs[0].pos, DVec3::new(5.5, 145.0, 8.5));
    assert_eq!(w.chest(at).unwrap().slots[0].map(|s| s.count), Some(1));
}

/// A bucket would let the base out again, so it leaves a custom fish be.
#[test]
fn a_bucket_takes_the_base_only() {
    let [_, _, koi] = embers();
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let (eye, fish) = (DVec3::new(4.5, 146.0, 4.5), DVec3::new(6.5, 145.9, 4.5));
    let take = |spawn: &dyn Fn(&mut Entities)| {
        let mut e = Entities::new(3);
        spawn(&mut e);
        let mut inventory = Inventory::default();
        inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
        e.capture_water_creature(&world, &mut inventory, 0, false, eye, DVec3::X, 4.0)
    };
    assert!(take(&|e| e.spawn(MobKind::Cod, fish)));
    assert!(!take(&|e| _ = e.spawn_custom(koi, fish)));
}

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    host: PlayerSession,
}

impl Game {
    fn new() -> Self {
        embers();
        let mut world = World::new_remote(Arc::new(Generator::new(1)), 2);
        for x in -1..=1 {
            for z in -1..=1 {
                world.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
            }
        }
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        Self { world, entities: Entities::new(1), rules: GameRules::default(), host }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host }];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        Server::new(players, Dimension::Overworld, levels, &self.rules, 7).run(0, PermissionLevel::Owners, line)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }
}

#[test]
fn commands_name_it() {
    let mut g = Game::new();
    assert_eq!(g.ok("summon embers:ember_wolf ~ ~ ~2"), "Summoned new Ember Wolf");
    let m = &g.entities.mobs[0];
    assert_eq!((m.kind, m.custom_id(), m.health), (MobKind::Wolf, Some("embers:ember_wolf"), 30.0));
    let wolf = "@e[type=wolf,limit=1]";
    assert_eq!(
        g.ok(&format!("attribute {wolf} max_health get")),
        "The value of attribute Max Health for entity Ember Wolf is 30.0"
    );
    assert!(g.ok(&format!("attribute {wolf} attack_damage get")).ends_with("is 6.0"));
    assert_eq!(g.ok(&format!("data get entity {wolf} Health")), "Ember Wolf has the following entity data: 30.0f");
    assert_eq!(g.ok("execute summon embers:ghoul run data get entity @s Health").split(' ').next(), Some("Ghoul"));
    assert_eq!(g.ok("kill @e[type=wolf]"), "Killed Ember Wolf");
    // `/summon` with NBT lays it over the custom mob.
    g.ok("summon embers:ghoul ~ ~ ~ {CustomName:\"Grim\",Tags:[\"x\"]}");
    let grim = g.entities.mobs.last().unwrap();
    assert_eq!((grim.shown_name(), grim.custom_id()), ("Grim".into(), Some("embers:ghoul")));
    for (bad, full) in
        [("embers:nothing", "embers:nothing"), ("nothing", "minecraft:nothing"), ("other:ghoul", "other:ghoul")]
    {
        let reply = g.run(&format!("summon {bad}"));
        assert!(reply.errors[0].contains(&format!("Can't find element '{full}'")), "{reply:?}");
    }
    assert!(g.run("summon embers:ember_wolf ~ ~ ~ extra").errors[0].len() > 1);
}

/// The table a data pack (or a mod's own `data/` folder) defines, and a biome
/// tag of the pack's that decides where a custom mob spawns.
#[test]
fn packs_supply_its_loot_and_biomes() {
    let [wolf, ghoul, koi] = embers();
    let _lock = common::lock();
    let table = |item: &str, count: u32| {
        format!(
            r#"{{"type": "minecraft:entity", "pools": [{{"rolls": 1, "entries": [{{"type": "minecraft:item", "name": "{item}",
                "modifier": {{"type": "minecraft:set_count", "count": {count}}}}}]}}]}}"#
        )
    };
    let drops = |def: Option<&'static Definition>, kind: MobKind| {
        let mut e = Entities::new(5);
        match def {
            Some(def) => _ = e.spawn_custom(def, DVec3::ZERO),
            None => e.spawn(kind, DVec3::ZERO),
        }
        e.mobs[0].health = 0.0;
        e.mobs[0].dying = Some(0.0);
        e.drop_loot(kind, DVec3::ZERO);
        e.items.iter().map(|i| (i.stack.item, i.stack.count)).collect::<Vec<_>>()
    };
    let at = |category, biome| spawning::list(category, biome).iter().map(|d| d.name.as_str()).collect::<Vec<_>>();
    // Before any pack: the table and the tag exist nowhere.
    assert_eq!(drops(Some(wolf), MobKind::Wolf), []);
    assert!(at(MobCategory::Creature, "desert").is_empty());
    for biome in ["nether_wastes", "warped_forest"] {
        assert_eq!(at(MobCategory::Monster, biome), ["Ghoul"], "{biome}");
        assert!(at(MobCategory::Creature, biome).is_empty());
    }
    assert!(at(MobCategory::Monster, "desert").is_empty());

    let world = common::world_dir("custom-mobs", "loot");
    common::pack(
        &world,
        "embers",
        &[
            ("data/embers/loot_table/entities/ember_wolf.json", &table("minecraft:blaze_powder", 3)),
            ("data/minecraft/loot_table/entities/wolf.json", &table("minecraft:bone", 2)),
            ("data/minecraft/loot_table/entities/zombie.json", &table("minecraft:diamond", 1)),
            (
                "data/embers/tags/worldgen/biome/hot.json",
                r##"{"values": ["minecraft:desert", "#minecraft:is_badlands"]}"##,
            ),
        ],
    );
    common::install(&world);
    assert_eq!(drops(Some(wolf), MobKind::Wolf), [(Item::BLAZE_POWDER, 3)]);
    assert_eq!(drops(None, MobKind::Wolf), [(Item::BONE, 2)], "the base has its own table");
    assert_eq!(drops(Some(ghoul), MobKind::Zombie), [(Item::DIAMOND, 1)], "no table of its own: its base's");
    assert_eq!(drops(Some(koi), MobKind::Cod), [], "a table nothing defines");
    assert_eq!(at(MobCategory::Creature, "desert"), ["Ember Wolf"]);
    assert_eq!(at(MobCategory::Creature, "eroded_badlands"), ["Ember Wolf"]);
    assert!(at(MobCategory::Creature, "plains").is_empty());
    let _ = std::fs::remove_dir_all(world);
}
