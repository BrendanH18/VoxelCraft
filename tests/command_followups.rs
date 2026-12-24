//! v1.6 Track 5: v1.5's command follow-ups, run in a headless game: mobs
//! and other entities as score holders, `/execute store` through a nested
//! `/execute`, `/summon lightning_bolt` with NBT and world commands the game
//! refuses. See
//! `docs/verification/2026-12-06-v1.6-track-5-command-followups.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::data::CommandStorage;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::holder::Uuid;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::difficulty::Difficulty;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo", in an empty sky, with the world's
/// scoreboard and command storage.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    board: Scoreboard,
    storage: CommandStorage,
    difficulty: Difficulty,
    hardcore: bool,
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
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![
                ("Ada", PlayerSession::new(PlayerId::HOST, FEET)),
                ("Bo", PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0)),
            ],
            board: Scoreboard::default(),
            storage: CommandStorage::default(),
            difficulty: Difficulty::Normal,
            hardcore: false,
        }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players.collect(), Dimension::Overworld, levels, &self.rules, 7);
        server.scoreboard = Some(&mut self.board);
        server.storage = Some(&mut self.storage);
        server.difficulty = Some(self.difficulty);
        server.hardcore = self.hardcore;
        server.run(0, PermissionLevel::Owners, line)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        // No `{line}` message: some lines carry a mob's UUID, which CodeQL's
        // cleartext-logging query reports. `track_caller` names the line.
        assert_eq!(reply.errors, Vec::<String>::new());
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    /// What the game does each tick: `Scoreboard.entityRemoved` for entity
    /// holders the level no longer keeps.
    fn tick_holders(&mut self) {
        let mut kept = rustc_hash::FxHashSet::default();
        self.entities.holder_uuids(&mut kept);
        self.board.forget_removed(|u| kept.contains(&u));
    }

    fn zombie_uuid(&self) -> Uuid {
        self.entities.mobs.iter().find(|m| m.kind == MobKind::Zombie).expect("the zombie").uuid
    }
}

/// Item 2: a mob holds scores and a team by its UUID, `/scoreboard players
/// list` shows it, the UUID is saved, and killing the mob resets its scores
/// and takes it off its team (`Scoreboard.entityRemoved`).
#[test]
fn mobs_hold_scores_by_uuid_until_they_are_removed() {
    let mut g = Game::new();
    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b}");
    g.ok("summon pig 4.5 150 12.5");
    g.ok("scoreboard objectives add o dummy");
    g.ok("team add red");
    assert!(!g.zombie_uuid().is_some(), "an entity nobody names has no UUID yet");
    assert_eq!(g.ok("scoreboard players set @e[type=zombie] o 5"), "Set [o] for Zombie to 5");
    let uuid = g.zombie_uuid();
    assert!(uuid.is_some());
    let name = uuid.to_string();
    assert_eq!(g.board.score(&name, "o").map(|s| s.value), Some(5));
    assert_eq!(g.ok("scoreboard players list"), format!("There are 1 tracked entity/entities: {name}"));
    assert_eq!(g.ok("team join red @e[type=zombie]"), "Added Zombie to team [red]");
    assert_eq!(g.ok("execute if entity @e[team=red]"), "Test passed. Count: 1");
    assert_eq!(g.ok("execute if entity @e[scores={o=5}]"), "Test passed. Count: 1");
    // The UUID names the entity in a selector, as Java's does.
    assert_eq!(g.ok(&format!("scoreboard players get {name} o")), "Zombie has 5 [o]");
    assert_eq!(g.ok(&format!("execute if entity {name}")), "Test passed. Count: 1");

    // Saved with the level and read back.
    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let mut reloaded = Entities::new(1);
    reloaded.load_props(&props);
    assert_eq!(reloaded.mobs.iter().find(|m| m.kind == MobKind::Zombie).map(|m| m.uuid), Some(uuid));

    // Seen by the level, then killed: the scores and the team go.
    g.tick_holders();
    assert!(g.board.score(&name, "o").is_some());
    g.ok("kill @e[type=zombie]");
    g.entities.mobs.retain(|m| m.kind != MobKind::Zombie);
    g.tick_holders();
    assert_eq!(g.board.score(&name, "o"), None);
    assert!(g.board.team_of(&name).is_none());
    assert_eq!(g.ok("scoreboard players list"), "There are no tracked entities");
}

/// Item 2: a holder no level has shown (its entity is in a dimension not
/// loaded) keeps its scores.
#[test]
fn holders_of_entities_not_loaded_keep_their_scores() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add o dummy");
    let far = "01234567-89ab-4def-bedc-ba9876543210";
    g.ok(&format!("scoreboard players set {far} o 2"));
    g.tick_holders();
    g.tick_holders();
    assert_eq!(g.board.score(far, "o").map(|s| s.value), Some(2));
}

/// Item 5: `run execute …` goes on with the same chain, so the outer
/// `store` sees each final command's result (the last one written wins),
/// not the nested chain's total.
#[test]
fn execute_store_through_a_nested_execute_stores_each_result() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add o dummy");
    g.ok("scoreboard players set Ada o 3");
    g.ok("scoreboard players set Bo o 4");
    g.ok("execute store result storage t v int 1 run execute as @a run scoreboard players get @s o");
    assert_eq!(g.ok("data get storage t v"), "Storage minecraft:t has the following contents: 4");
    g.ok("execute store result score #sum o run execute as @a run execute as @s run scoreboard players get @s o");
    assert_eq!(g.board.score("#sum", "o").map(|s| s.value), Some(4));
    g.ok("execute store success storage t s int 1 run execute as @a run scoreboard players get @s o");
    assert_eq!(g.ok("data get storage t s"), "Storage minecraft:t has the following contents: 1");
}

/// Item 8: `/summon lightning_bolt` reads `Entity.load`'s keys: its name
/// shows in the message and `Silent` drops the thunder.
#[test]
fn summoned_lightning_honours_its_nbt() {
    let mut g = Game::new();
    assert_eq!(g.ok("summon lightning_bolt 8 150 8"), "Summoned new Lightning Bolt");
    assert!(!g.entities.lightning.last().expect("a bolt").silent());
    assert_eq!(g.ok("summon lightning_bolt 8 150 8 {CustomName:\"Zap\",Silent:1b}"), "Summoned new Zap");
    assert!(g.entities.lightning.last().expect("a bolt").silent());
}

/// Item 9: a world command the game refuses fails here, so stores and
/// success counts see the failure, as Java's dispatcher's do.
#[test]
fn refused_world_commands_are_not_successes() {
    let mut g = Game::new();
    g.difficulty = Difficulty::Hard;
    g.hardcore = true;
    assert_eq!(g.err("difficulty hard"), "The difficulty did not change; it is already set to Hard");
    // The run fails with its message, and the store records the failure.
    let reply = g.run("execute store success storage t ok byte 1 run difficulty hard");
    assert_eq!(reply.errors, ["The difficulty did not change; it is already set to Hard"]);
    assert_eq!(g.ok("data get storage t ok"), "Storage minecraft:t has the following contents: 0b");
    // Another difficulty succeeds with result 0 (Hardcore stays Hard).
    g.ok("execute store success storage t ok byte 1 run difficulty easy");
    assert_eq!(g.ok("data get storage t ok"), "Storage minecraft:t has the following contents: 1b");
    g.ok("execute store result storage t r int 1 run difficulty peaceful");
    assert_eq!(g.ok("data get storage t r"), "Storage minecraft:t has the following contents: 0");
    assert_eq!(g.err("gamerule no_such_rule"), "unknown gamerule: no_such_rule");
}

/// Item 1: the stack tag carries every component, so `/data` moves a stack
/// with its book, keeps the components a changed item's tag still carries,
/// and drops them for a bare replacement, as Java's `ItemStack.CODEC` does.
#[test]
fn data_moves_stacks_with_all_their_components() {
    use voxelcraft::inventory::components::Payload;
    let mut g = Game::new();
    g.ok("setblock 10 150 10 chest");
    let p = IVec3::new(10, 150, 10);
    let book = "{Slot:0b,id:\"minecraft:written_book\",count:1,components:{\"minecraft:written_book_content\":\
                {title:{raw:\"Tale\"},author:\"Ada\",pages:[{raw:\"once\"},\"twice\"],resolved:1b}}}";
    g.ok(&format!("data modify block 10 150 10 Items append value {book}"));
    let pages = |g: &Game, slot: usize| match g.world.chest(p).unwrap().slots[slot].and_then(|s| s.payload) {
        Some(p) => match p.get() {
            Payload::WrittenBook(b) => b.pages.clone(),
            _ => Vec::new(),
        },
        None => Vec::new(),
    };
    assert_eq!(pages(&g, 0), ["once", "twice"]);
    // Moved to another slot: the book keeps its pages.
    g.ok("data modify block 10 150 10 Items[0].Slot set value 4b");
    assert!(g.world.chest(p).unwrap().slots[0].is_none());
    assert_eq!(pages(&g, 4), ["once", "twice"]);
    // A trimmed chestplate changed to another item keeps its trim.
    g.ok("data modify block 10 150 10 Items append value {Slot:1b,id:\"minecraft:diamond_chestplate\",count:1,\
          components:{\"minecraft:trim\":{pattern:\"minecraft:coast\",material:\"minecraft:gold\"}}}");
    g.ok("data modify block 10 150 10 Items[{Slot:1b}].id set value \"minecraft:iron_chestplate\"");
    let armor = g.world.chest(p).unwrap().slots[1].unwrap();
    assert_eq!(armor.item, voxelcraft::java_registry::item("iron_chestplate", "").unwrap());
    assert!(armor.trim.is_some());
    // Replaced by the same item with no components: the pages go.
    g.ok("data modify block 10 150 10 Items[{Slot:4b}] set value {Slot:4b,id:\"minecraft:written_book\",count:1}");
    assert!(pages(&g, 4).is_empty());
    assert_eq!(g.world.chest(p).unwrap().slots[4].map(|s| s.item), Some(voxelcraft::item::Item::WRITTEN_BOOK));
}

/// v1.10 Track 6 (DEF-03): arrows, tridents, primed TNT, End crystals and
/// the fight's dragon hold scores by UUID as Java's entities do; the UUIDs
/// are saved with each, and an entity that goes takes its scores with it.
#[test]
fn projectiles_tnt_crystals_and_the_dragon_hold_scores() {
    use voxelcraft::entity::dragon::Fight;
    use voxelcraft::entity::trident::Throw;
    let mut g = Game::new();
    g.ok("scoreboard objectives add o dummy");
    g.entities.shoot_arrow(FEET + DVec3::Y, DVec3::X, 0.1, true);
    g.entities.prime_tnt(IVec3::new(4, 150, 4), false, None);
    let throw = Throw {
        owner: PlayerId::HOST,
        eye: FEET + DVec3::Y,
        y_rot: 0.0,
        x_rot: 0.0,
        carry: DVec3::ZERO,
        on_ground: true,
        creative: false,
    };
    g.entities.throw_trident(voxelcraft::inventory::Stack::new(voxelcraft::weapons::TRIDENT, 1), throw);
    g.entities.crystals.place(FEET + DVec3::Z * 3.0);
    let end = Generator::for_dimension(1, Dimension::End);
    g.entities.fight = Some(Fight::new(end.end().expect("the End")));
    // One command names them all, so each draws its own UUID (this
    // harness seeds every command's server alike).
    assert_eq!(g.ok("scoreboard players set @e o 9"), "Set [o] for 7 entities to 9");
    let kinds = [("arrow", 1), ("tnt", 2), ("trident", 3), ("end_crystal", 4), ("ender_dragon", 5)];
    for (kind, n) in kinds {
        g.ok(&format!("scoreboard players set @e[type={kind}] o {n}"));
        assert_eq!(g.ok(&format!("execute if entity @e[type={kind},scores={{o={n}}}]")), "Test passed. Count: 1");
    }
    let uuids = [
        g.entities.arrows[0].uuid,
        g.entities.tnt[0].uuid,
        g.entities.tridents[0].uuid,
        g.entities.crystals.list[0].uuid,
        g.entities.fight.as_ref().and_then(|f| f.dragon.as_ref()).expect("the dragon").uuid,
    ];
    for (u, (kind, n)) in uuids.iter().zip(kinds) {
        assert!(u.is_some(), "{kind}");
        assert_eq!(g.board.score(&u.to_string(), "o").map(|s| s.value), Some(n), "{kind}");
    }
    assert_eq!(g.ok("execute if entity @e[scores={o=1..5}]"), "Test passed. Count: 5");

    // Saved with the level (and the fight's own record) and read back.
    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let fight = g.entities.fight.as_ref().unwrap().serialize(&g.entities.crystals);
    let mut reloaded = Entities::new(1);
    reloaded.load_props(&props);
    reloaded.fight = Some(Fight::load(end.end().unwrap(), Some(&fight)));
    let back = [
        reloaded.arrows.first().map(|a| a.uuid),
        reloaded.tnt.first().map(|t| t.uuid),
        reloaded.tridents.first().map(|t| t.uuid),
        reloaded.crystals.list.first().map(|c| c.uuid),
        reloaded.fight.as_ref().and_then(|f| f.dragon.as_ref()).map(|d| d.uuid),
    ];
    assert_eq!(back, uuids.map(Some));
    // A fight saved before v1.10 (no `uuid` section) still loads its dragon.
    let old = fight.split(';').filter(|s| !s.starts_with("uuid ")).collect::<Vec<_>>().join(";");
    let old = Fight::load(end.end().unwrap(), Some(&old));
    assert!(old.dragon.as_ref().is_some_and(|d| !d.uuid.is_some()));

    // Gone from the level: their scores go.
    g.tick_holders();
    g.entities.arrows.clear();
    g.entities.tnt.clear();
    g.tick_holders();
    assert_eq!(g.board.score(&uuids[0].to_string(), "o"), None);
    assert_eq!(g.board.score(&uuids[1].to_string(), "o"), None);
    assert_eq!(g.board.score(&uuids[4].to_string(), "o").map(|s| s.value), Some(5));
}
