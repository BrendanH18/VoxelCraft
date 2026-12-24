//! v1.14 Track 19: minecarts through commands: `/summon` of each kind and
//! the block set in one by `DisplayState` and `DisplayOffset` (Java
//! 26.4.1's `AbstractMinecart`), read and written by `/data` and kept by a
//! save. See `docs/verification/2026-12-23-v1.14-track-19-standing.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::minecart::{CartKind, Minecart};
use voxelcraft::entity::targets::Key;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    host: PlayerSession,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let loaded = |world: &World| world.is_loaded(FEET.floor().as_ivec3());
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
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

    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    fn cart(&self) -> &Minecart {
        self.entities.minecarts.last().expect("a cart")
    }
}

/// Each kind stands where it was put, with its own block and Java's name.
#[test]
fn summon_makes_each_minecart() {
    let mut g = Game::new();
    for (id, kind, name) in [
        ("minecart", CartKind::Rideable, "Minecart"),
        ("minecraft:chest_minecart", CartKind::Chest, "Minecart with Chest"),
        ("command_block_minecart", CartKind::CommandBlock, "Minecart with Command Block"),
        ("furnace_minecart", CartKind::Furnace, "Minecart with Furnace"),
        ("hopper_minecart", CartKind::Hopper, "Minecart with Hopper"),
        ("tnt_minecart", CartKind::Tnt, "Minecart with TNT"),
    ] {
        assert_eq!(g.ok(&format!("summon {id} 4.5 151 4.5")), format!("Summoned new {name}"));
        assert_eq!((g.cart().kind, g.cart().pos), (kind, DVec3::new(4.5, 151.0, 4.5)));
        assert_eq!(g.cart().shown_block().0.is_some(), kind != CartKind::Rideable, "{id}");
    }
    assert_eq!(g.entities.minecarts.len(), 6);
    assert_eq!(
        g.err("summon spawner_minecart"),
        "Can't find element 'minecraft:spawner_minecart' of type 'minecraft:entity_type'"
    );
    assert_eq!(g.err("summon minecart 40000000 100 0"), "Invalid position for summon");
}

/// `DisplayState` and `DisplayOffset`, by `/summon` and `/data`, as
/// `BlockState.CODEC` reads and writes them, kept by a save.
#[test]
fn a_command_sets_the_block_in_a_cart() {
    let mut g = Game::new();
    g.ok("summon minecart 4.5 151 4.5 {DisplayState:\"minecraft:glowstone\",DisplayOffset:3}");
    assert_eq!(g.cart().shown_block(), (Some(Block::GLOWSTONE), 3));
    let get = "data get entity @e[type=minecart,limit=1]";
    let says = |what: &str| format!("Minecart has the following entity data: {what}");
    assert_eq!(g.ok(&format!("{get} DisplayState")), says("\"minecraft:glowstone\""));
    assert_eq!(g.ok(&format!("{get} DisplayOffset")), says("3"));
    let on = "entity @e[type=minecart,limit=1]";
    g.ok(&format!(
        "data merge {on} {{DisplayState:{{id:\"minecraft:furnace\",properties:{{facing:\"west\",lit:\"true\"}}}}}}"
    ));
    assert_eq!(g.cart().shown_block(), (Some(Block::LIT_FURNACE.with_facing(Facing::West)), 3));
    assert_eq!(g.ok(&format!("{get} DisplayState.properties.facing")), says("\"west\""));
    // Saved and read back, and a cart no command touched beside it.
    g.ok("summon chest_minecart 6.5 151 4.5");
    let text = g.entities.minecarts_to_string();
    let mut again = Entities::new(1);
    again.load_minecarts(&text);
    assert_eq!(again.minecarts[0].shown_block(), (Some(Block::LIT_FURNACE.with_facing(Facing::West)), 3));
    assert_eq!(again.minecarts[1].shown_block(), (Some(Block::CHEST.with_facing(Facing::North)), 8));
    assert_eq!(again.minecarts_to_string(), text);
    // Taken away, it shows its own again.
    g.ok(&format!("data remove {on} DisplayState"));
    g.ok(&format!("data remove {on} DisplayOffset"));
    assert_eq!(g.entities.minecarts[0].shown_block(), (None, 6));
    assert!(g.err(&format!("{get} DisplayState")).starts_with("Found no elements matching"));
    // What names no block leaves the cart its kind's own.
    let chest = "entity @e[type=chest_minecart,limit=1]";
    g.ok(&format!("data merge {chest} {{DisplayState:\"minecraft:no_such_block\",DisplayOffset:12}}"));
    assert_eq!(g.entities.minecarts[1].shown_block(), (Some(Block::CHEST.with_facing(Facing::North)), 12));
    // The rest of the cart is as it was.
    assert_eq!(g.entities.minecarts[1].pos, DVec3::new(6.5, 151.0, 4.5));
}

/// Commands call each cart, boat and raft by the name Java gives it.
#[test]
fn what_carries_a_player_has_java_s_name() {
    let java: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/java/26.4/statistics.json")).expect("the fixture");
    let java: Vec<&str> = java["entities"].as_array().expect("entities").iter().filter_map(|e| e.as_str()).collect();
    let mut e = Entities::new(1);
    let boats = (0..11).flat_map(|wood| [false, true].map(|chest| CartKind::Boat { wood, chest }));
    let carts = [CartKind::Rideable, CartKind::Chest, CartKind::Hopper, CartKind::Tnt, CartKind::Furnace];
    for kind in boats.chain(carts).chain([CartKind::CommandBlock, CartKind::Cushion { colour: 3 }]) {
        e.spawn_cart(kind, FEET);
        let key = Key::Cart(e.minecarts.len() - 1);
        let ours = format!("{}={}", e.target_type(key), e.target_name(key));
        assert!(java.contains(&ours.as_str()), "{kind:?}: {ours}");
    }
}
