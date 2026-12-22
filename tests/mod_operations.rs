//! v1.13 Track 6: the `world`, `entity` and `mob` operations on what mods
//! add: custom mobs and blocks. A process registers those once, so they have
//! a file of their own; the operations on the game's own things are
//! `src/mods/tests/world_entity_mob.rs`. See
//! `docs/verification/2026-12-22-v1.13-track-6-world-entity-mob-operations.md`.
use std::sync::{Arc, Once};

use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use voxelcraft::commands::{LevelRef, PlayerRef, Server, offline_uuid};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::mods::{Access, Event, Installed, Mods, Side, View, WorldInfo, mobs};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

#[path = "mod_content/gems.rs"]
mod gems;
#[allow(dead_code)]
#[path = "fixtures/mods/support.rs"]
mod support;

fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        gems::load(&[gems::gems(), gems::alloys()]);
        mobs::register("embers", "ember_wolf", r#"{"name": "Ember Wolf", "base": "wolf", "health": 30}"#).unwrap();
        mobs::register("embers", "ghoul", r#"{"name": "Ghoul", "base": "zombie"}"#).unwrap();
    });
}

struct Scene {
    mods: Mods,
    world: World,
    entities: Entities,
    player: PlayerSession,
    rules: GameRules,
    /// The game gives each batch another too.
    seed: u64,
}

const HERE: &str = "minecraft:overworld";

impl Scene {
    fn new(name: &str) -> Scene {
        register();
        let dir = std::env::temp_dir().join(format!("vc-mod-ops-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("puppet")).unwrap();
        std::fs::write(dir.join("puppet/mod.json"), support::manifest("puppet", json!({"server": "m.wasm"}))).unwrap();
        std::fs::write(dir.join("puppet/m.wasm"), support::puppet()).unwrap();
        let installed = Installed::load(&dir);
        assert_eq!(installed.refused(), []);
        let mods = Mods::start(&installed, Side::Server, WorldInfo::default());
        let _ = std::fs::remove_dir_all(&dir);
        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            world.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
        let player = PlayerSession::new(PlayerId(1), DVec3::new(8.5, 145.0, 8.5));
        Scene { mods, world, entities: Entities::new(7), player, rules: GameRules::default(), seed: 7 }
    }

    fn op(&mut self, request: Value) -> Result<Value, String> {
        let players = vec![PlayerRef { name: "Host".into(), selected: 0, session: &mut self.player }];
        let level = LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities };
        let mut server = Server::new(players, Dimension::Overworld, vec![level], &self.rules, self.seed);
        self.seed += 2;
        let mut view = View::default();
        self.mods.refill();
        let access = Access { server: &mut server, view: &mut view };
        let reply = self.mods.call("puppet", Event::Message, request, Some(access)).unwrap().unwrap();
        match reply.get("ok") {
            Some(value) => Ok(value.clone()),
            None => Err(reply["error"].as_str().unwrap().to_owned()),
        }
    }

    #[track_caller]
    fn ok(&mut self, request: Value) -> Value {
        let shown = request.to_string();
        self.op(request).unwrap_or_else(|e| panic!("{shown}: {e}"))
    }

    #[track_caller]
    fn summon(&mut self, kind: &str, x: f64) -> Value {
        self.ok(json!({"op": "entity.summon", "level": HERE, "pos": [x, 145, 4.5], "type": kind}))
    }

    #[track_caller]
    fn found(&mut self, kind: &str) -> Vec<Value> {
        let found = self.ok(json!({"op": "entity.find", "level": HERE, "type": kind}));
        found.as_array().unwrap().iter().map(|e| e["uuid"].clone()).collect()
    }
}

#[test]
fn a_custom_mob_goes_by_its_own_id_and_its_bases() {
    let mut s = Scene::new("ids");
    let ember = s.summon("embers:ember_wolf", 4.5);
    let wolf = s.summon("wolf", 9.5);
    let told = s.ok(json!({"op": "entity.get", "entity": ember}));
    assert_eq!((&told["type"], &told["base"]), (&json!("embers:ember_wolf"), &json!("minecraft:wolf")));
    assert_eq!((&told["name"], &told["max_health"]), (&json!("Ember Wolf"), &json!(30.0)));
    assert_eq!(s.found("embers:ember_wolf"), std::slice::from_ref(&ember));
    assert_eq!(s.found("minecraft:wolf"), [ember.clone(), wolf]);
    let ray = json!({"op": "world.raycast", "level": HERE, "from": [4.5, 150, 4.5], "direction": [0, -1, 0],
        "distance": 10, "entities": true});
    assert_eq!(s.ok(ray)["type"], "embers:ember_wolf");
    // It stays what it is when its data is written back.
    for form in ["json", "snbt"] {
        let data = s.ok(json!({"op": "entity.data", "entity": ember, "as": form}));
        let merge = json!({"op": "entity.merge_data", "entity": ember, "data": data});
        assert_eq!(s.ok(merge), false, "{form}");
    }
    assert_eq!(s.ok(json!({"op": "entity.get", "entity": ember})), told);
    // A spawner keeps only the game's own.
    let spawner = json!({"op": "world.set_block", "level": HERE, "pos": [1, 140, 1], "block": "spawner",
        "data": {"SpawnData": {"entity": {"id": "embers:ghoul"}}}});
    assert!(s.op(spawner).unwrap_err().contains("a mod's mob"));
}

#[test]
fn a_mob_becomes_a_custom_one_and_its_base_again() {
    let mut s = Scene::new("variant");
    let zombie = s.summon("zombie", 4.5);
    let variant = |v: Value| json!({"op": "mob.variant", "entity": zombie, "variant": v});
    assert_eq!(s.ok(variant(json!("embers:ghoul"))), Value::Null);
    let told = s.ok(json!({"op": "entity.get", "entity": zombie}));
    assert_eq!((&told["type"], &told["base"]), (&json!("embers:ghoul"), &json!("minecraft:zombie")));
    let error = s.op(variant(json!("embers:ember_wolf"))).unwrap_err();
    assert!(error.starts_with("\"variant\"") && error.contains("made from a"), "{error}");
    assert!(s.op(variant(json!("embers:nothing"))).unwrap_err().contains("no custom mob"));
    assert_eq!(s.ok(variant(Value::Null)), Value::Null);
    assert_eq!(s.ok(json!({"op": "entity.get", "entity": zombie}))["type"], "minecraft:zombie");
    // And does as it is told.
    let intent = json!({"op": "mob.intent", "entity": zombie, "attack": offline_uuid("Host")});
    assert_eq!(s.ok(intent), Value::Null);
    assert!(s.entities.mobs[0].custom_id().is_none());
    assert_eq!(s.ok(json!({"op": "mob.clear_intent", "entity": zombie})), true);
}

#[test]
fn a_mods_blocks_are_set_found_and_numbered() {
    let mut s = Scene::new("blocks");
    let id = Block::from_name("gems:ruby_ore").unwrap();
    let set = json!({"op": "world.set_block", "level": HERE, "pos": [4, 140, 4], "block": "gems:ruby_ore"});
    assert_eq!(s.ok(set), true);
    assert_eq!(s.ok(json!({"op": "world.state_id", "block": "gems:ruby_ore"})), json!(id.0));
    let read = s.ok(json!({"op": "world.block", "level": HERE, "pos": [4, 140, 4]}));
    assert_eq!(read["id"], "gems:ruby_ore");
    let find = json!({"op": "world.find_blocks", "level": HERE, "from": [0, 138, 0], "to": [9, 142, 9], "block": read});
    assert_eq!(s.ok(find), json!([[4, 140, 4]]));
}
