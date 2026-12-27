//! v1.13 Track 6: the `world`, `entity` and `mob` operations on a small
//! world with two levels and two players. Real servers with a guest, saves
//! and odd requests by the thousand are in `app::mods::tests`, and custom
//! mobs in `tests/mod_operations.rs`.

use glam::{DVec3, IVec2, IVec3};

use super::*;
use crate::commands::{Output, PlayerRef, offline_uuid};
use crate::entity::PlayerId;
use crate::inventory::Stack;
use crate::item::Item;
use crate::mods::limits;
use crate::session::PlayerSession;
use crate::world::block::{Block, STATE_CAPACITY};

/// Flat, with its first air at y 60: nine columns of each level around the origin: x and z from
/// -32 to 63.
struct Scene {
    mods: Mods,
    _folder: Folder,
    levels: Vec<(Dimension, World, Entities)>,
    players: Vec<(&'static str, PlayerSession)>,
    rules: GameRules,
    outputs: Vec<Output>,
    /// The game gives each batch another too.
    seed: u64,
}

const HERE: &str = "minecraft:overworld";
const NETHER: &str = "minecraft:the_nether";

impl Scene {
    fn new(name: &str) -> Scene {
        let folder = Folder::new(name);
        folder.code("puppet", &puppet());
        let level = |dimension| {
            let mut world =
                World::new_headless(Arc::new(Generator::for_dimension(7, dimension)), Default::default(), 2);
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                world.load_test_column(IVec2::new(x, z), 59);
            }
            (dimension, world, Entities::new(7))
        };
        let player = |id, x| PlayerSession::new(PlayerId(id), DVec3::new(x, 61.0, 0.5));
        Scene {
            mods: folder.start(),
            _folder: folder,
            levels: vec![level(Dimension::Overworld), level(Dimension::Nether)],
            players: vec![("Host", player(1, 0.5)), ("Alex", player(2, 4.5))],
            rules: GameRules::default(),
            outputs: Vec::new(),
            seed: 7,
        }
    }

    /// Puts data in a block without a mod's bounds.
    fn set_data(&mut self, pos: [i32; 3], data: &Value) {
        let levels = self.levels.iter_mut();
        let levels = levels.map(|(d, world, entities)| LevelRef { dimension: *d, world, entities }).collect();
        let mut server = Server::new(Vec::new(), Dimension::Overworld, levels, &self.rules, 1);
        let p = IVec3::from_array(pos);
        let old = crate::commands::block_nbt::block_data(server.levels[0].world, p).unwrap();
        let new = crate::mods::data::merged(&old, data).unwrap();
        assert_eq!(server.mod_set_block_data(0, p, &old, new), Ok(true));
    }

    fn op(&mut self, request: Value) -> Result<Value, String> {
        let players = self.players.iter_mut();
        let players = players.map(|(name, session)| PlayerRef { name: (*name).into(), selected: 0, session }).collect();
        let levels = self.levels.iter_mut();
        let levels = levels.map(|(d, world, entities)| LevelRef { dimension: *d, world, entities }).collect();
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, self.seed);
        let mut view = View::default();
        self.seed += 2;
        self.mods.refill();
        let result = op(&self.mods, request, Some(Access { server: &mut server, view: &mut view }));
        self.outputs.append(&mut server.outputs);
        result
    }

    #[track_caller]
    fn ok(&mut self, request: Value) -> Value {
        let shown = request.to_string();
        self.op(request).unwrap_or_else(|e| panic!("{shown}: {e}"))
    }

    /// The request is refused, and the error has this in it.
    #[track_caller]
    fn no(&mut self, request: Value, says: &str) {
        let shown = request.to_string();
        let shown: String = shown.chars().take(300).collect();
        match self.op(request) {
            Ok(v) => panic!("{shown}: went through: {v}"),
            Err(e) => assert!(e.contains(says), "{shown}: {e}"),
        }
        assert!(self.mods.is_running("puppet"), "{shown}");
    }

    fn world(&mut self) -> &mut World {
        &mut self.levels[0].1
    }

    fn entities(&mut self) -> &mut Entities {
        &mut self.levels[0].2
    }

    #[track_caller]
    fn block(&mut self, pos: [i32; 3]) -> String {
        self.ok(json!({"op": "world.block", "level": HERE, "pos": pos}))["id"].as_str().unwrap().to_owned()
    }

    #[track_caller]
    fn put(&mut self, pos: [i32; 3], block: &str) {
        self.ok(json!({"op": "world.set_block", "level": HERE, "pos": pos, "block": block}));
    }

    #[track_caller]
    fn summon(&mut self, kind: &str, pos: [f64; 3]) -> String {
        let id = self.ok(json!({"op": "entity.summon", "level": HERE, "pos": pos, "type": kind}));
        id.as_str().unwrap().to_owned()
    }

    #[track_caller]
    fn get(&mut self, id: &str) -> Value {
        self.ok(json!({"op": "entity.get", "entity": id}))
    }
}

/// `request` with one argument another.
fn with(request: &Value, name: &str, v: Value) -> Value {
    let mut request = request.clone();
    request[name] = v;
    request
}

fn without(request: &Value, name: &str) -> Value {
    let mut request = request.clone();
    request.as_object_mut().unwrap().remove(name).expect(name);
    request
}

const GONE: &str = "00000000-0000-4000-8000-000000000000";

// world

#[test]
fn a_block_is_read_and_set_like_the_command() {
    let mut s = Scene::new("w-set");
    assert_eq!(s.block([1, 60, 1]), "minecraft:air");
    let stairs = json!({"id": "minecraft:oak_stairs", "properties": {"facing": "north", "half": "top"}});
    let set = json!({"op": "world.set_block", "level": HERE, "pos": [1, 60, 1], "block": stairs});
    assert_eq!(s.ok(set.clone()), true);
    let there = s.ok(json!({"op": "world.block", "level": HERE, "pos": [1, 60, 1]}));
    assert_eq!((&there["id"], &there["properties"]["half"]), (&json!("minecraft:oak_stairs"), &json!("top")));
    assert_eq!(s.ok(with(&set, "block", there)), false, "nothing to change");
    // The number is the same one `block_get` sees.
    let id = s.ok(json!({"op": "world.state_id", "block": stairs}));
    assert_eq!(id, s.world().get_block(IVec3::new(1, 60, 1)).unwrap().0);
    assert_eq!(s.ok(json!({"op": "world.state_id", "block": "air"})), 0);

    // The modes.
    assert_eq!(s.ok(with(&with(&set, "mode", json!("keep")), "block", json!("stone"))), false);
    assert_eq!(s.block([1, 60, 1]), "minecraft:oak_stairs");
    assert_eq!(s.ok(with(&with(&set, "mode", json!("destroy")), "block", json!("stone"))), true);
    assert_eq!(s.world().drops.len(), 1, "it dropped");
    // Neighbours hear of it, except in strict.
    s.put([1, 61, 1], "torch");
    assert_eq!(s.ok(with(&with(&set, "mode", json!("strict")), "block", json!("air"))), true);
    assert_eq!(s.block([1, 61, 1]), "minecraft:torch");
    s.put([1, 60, 1], "stone");
    s.put([1, 60, 1], "air");
    assert_eq!(s.block([1, 61, 1]), "minecraft:air");

    // Data goes with a block that keeps some.
    let chest = json!({"op": "world.set_block", "level": HERE, "pos": [2, 60, 1], "block": "chest",
        "data": {"Items": [{"Slot": 3, "id": "minecraft:apple", "count": 5}]}});
    assert_eq!(s.ok(chest), true);
    let data = s.ok(json!({"op": "world.block_data", "level": HERE, "pos": [2, 60, 1]}));
    assert_eq!(data["Items"], json!([{"Slot": 3, "id": "minecraft:apple", "count": 5}]));

    for (name, bad, says) in [
        ("level", json!("minecraft:nowhere"), "\"level\""),
        ("level", json!(3), "\"level\""),
        ("level", json!("minecraft:the_end"), "isn't loaded"),
        ("pos", json!([1, 2]), "\"pos\""),
        ("pos", json!([1.5, 60, 1]), "\"pos\""),
        ("pos", json!([1e300, 60, 1]), "\"pos\""),
        ("pos", json!([64, 60, 1]), "\"pos\": that place isn't loaded"),
        ("pos", json!([1, 320, 1]), "\"pos\": that is outside"),
        ("pos", json!([1, -65, 1]), "\"pos\": that is outside"),
        ("pos", json!([i32::MIN, i32::MIN, i32::MIN]), "\"pos\": that is outside"),
        ("pos", json!([i32::MAX, 60, i32::MAX]), "\"pos\": that is outside"),
        ("block", json!("minecraft:nothing"), "\"block\""),
        ("block", json!(null), "\"block\""),
        ("mode", json!("quietly"), "\"mode\""),
        ("data", json!({"a": 1}), "\"data\": that block keeps none"),
    ] {
        s.no(with(&set, name, bad), says);
    }
    s.no(json!({"op": "world.state_id", "block": "#logs"}), "\"block\"");
    s.no(json!({"op": "world.block", "level": HERE, "pos": [-33, 60, 0]}), "isn't loaded");
}

/// A block that changes the light is charged for every cell it reaches, and
/// the same each time.
#[test]
fn a_block_costs_what_its_light_does() {
    let mut s = Scene::new("w-light");
    s.world().settle_light();
    let mut cost = |pos: [i32; 3], block: &str| {
        s.put(pos, block);
        limits::TICK_FUEL - s.mods.0.as_ref().unwrap().running().unwrap().slots[0].fuel
    };
    let stone = cost([5, 60, 5], "stone");
    let lamp = cost([5, 80, 5], "glowstone");
    // It lights every cell up to 14 steps away.
    assert!(lamp > stone + 3_000 * limits::LIGHT_CELL_FUEL, "{stone}, {lamp}");
    assert!(lamp < limits::EVENT_FUEL / 20, "{lamp}");
    let dark = cost([5, 80, 5], "air");
    assert!(dark > stone + 3_000 * limits::LIGHT_CELL_FUEL, "{dark}");
    assert_eq!(cost([5, 80, 5], "glowstone"), lamp);
    // The light of a fill waits for the tick, and isn't the next block's.
    let roof = json!({"op": "world.fill", "level": HERE, "from": [0, 90, 0], "to": [31, 90, 31], "block": "stone"});
    s.ok(roof);
    assert!(!s.world().light_settled());
    let mut cost = |pos: [i32; 3], block: &str| {
        s.put(pos, block);
        limits::TICK_FUEL - s.mods.0.as_ref().unwrap().running().unwrap().slots[0].fuel
    };
    assert_eq!(cost([5, 60, 9], "air"), cost([5, 60, 9], "air"));
}

#[test]
fn a_fill_is_the_commands_and_bounded() {
    let mut s = Scene::new("w-fill");
    let fill = json!({"op": "world.fill", "level": HERE, "from": [4, 63, 4], "to": [0, 60, 0], "block": "stone"});
    assert_eq!(s.ok(fill.clone()), 100);
    assert_eq!(s.ok(fill.clone()), 0, "nothing left to change");
    assert_eq!(s.ok(with(&fill, "mode", json!("keep"))), 0);
    let glass = with(&fill, "block", json!("glass"));
    assert_eq!(s.ok(with(&with(&glass, "mode", json!("outline")), "block", json!("dirt"))), 82);
    assert_eq!(s.ok(with(&glass, "filter", json!("#minecraft:dirt"))), 82);
    assert_eq!(s.ok(with(&glass, "filter", json!({"id": "stone"}))), 18);
    assert_eq!(s.ok(with(&with(&glass, "mode", json!("hollow")), "block", json!("dirt"))), 100);
    assert_eq!((s.block([2, 61, 2]), s.block([0, 60, 0])), ("minecraft:air".into(), "minecraft:dirt".into()));
    assert_eq!(s.ok(with(&with(&fill, "mode", json!("destroy")), "block", json!("air"))), 82);
    assert_eq!(s.world().drops.len(), 82);
    assert_eq!(s.ok(with(&fill, "mode", json!("strict"))), 100);

    // The largest box, whatever it does, leaves the mod running.
    let most = limits::FILL_BLOCKS as i32;
    let side = 32;
    let box_of = |blocks: i32| json!([side - 1, 100 + blocks / (side * side) - 1, side - 1]);
    let large = json!({"op": "world.fill", "level": HERE, "from": [0, 100, 0], "to": box_of(most), "block": "stone"});
    assert_eq!(most % (side * side), 0);
    assert_eq!(s.ok(large.clone()), most);
    let filtered = with(&with(&large, "filter", json!("stone")), "block", json!("dirt"));
    assert_eq!(s.ok(filtered.clone()), most);
    // Breaking what was there costs more, so fewer can be.
    let broken = limits::DESTROY_BLOCKS as i32;
    assert_eq!(broken % (side * side), 0);
    s.world().drops.clear();
    let destroy =
        with(&with(&with(&filtered, "mode", json!("destroy")), "filter", json!("dirt")), "to", box_of(broken));
    assert_eq!(s.ok(destroy.clone()), broken, "each broke and was put back");
    assert_eq!(s.world().drops.len(), broken as usize);
    s.no(with(&destroy, "to", box_of(broken + side * side)), "is the most");
    s.no(with(&large, "to", box_of(most + side * side)), "is the most");
    s.no(with(&large, "to", json!([i32::MAX, i32::MAX, i32::MAX])), "is the most");
    let ends =
        with(&with(&large, "from", json!([i32::MIN, i32::MIN, i32::MIN])), "to", json!([i32::MAX, i32::MAX, i32::MAX]));
    s.no(ends, "is the most");
    s.rules.set("max_block_modifications", "99").unwrap();
    s.no(fill.clone(), "99 is the most");
    s.rules.set("max_block_modifications", "100").unwrap();
    s.ok(fill.clone());
    s.rules = GameRules::default();

    // Nothing is done when a part isn't loaded.
    let out = with(&with(&fill, "from", json!([60, 80, 0])), "to", json!([70, 80, 0]));
    s.no(out, "\"to\": that place isn't loaded");
    assert_eq!(s.block([60, 80, 0]), "minecraft:air");
    s.world().unload_test_column(IVec2::new(0, 0));
    let through = with(&with(&fill, "from", json!([-5, 80, 0])), "to", json!([40, 80, 0]));
    s.no(through, "isn't loaded");
    assert_eq!((s.block([-5, 80, 0]), s.block([40, 80, 0])), ("minecraft:air".into(), "minecraft:air".into()));
    for (name, bad) in [
        ("from", json!("here")),
        ("to", json!(null)),
        ("block", json!("#logs")),
        ("filter", json!("#no_such_tag")),
        ("filter", json!("nothing")),
        ("mode", json!("replace_all")),
        ("mode", json!(1)),
    ] {
        s.no(with(&fill, name, bad), &format!("\"{name}\""));
    }
    s.no(with(&with(&fill, "mode", json!("keep")), "filter", json!("stone")), "\"filter\"");
}

/// What was read can be written back as it is, in either form, and onto a
/// new block or mob it makes the same.
#[test]
fn a_refused_mod_summon_keeps_the_original_in_a_just_loaded_chunk() {
    let mut s = Scene::new("mod-summon-reload");
    let pos = [40.5, 60., 4.5];
    let id = s.summon("pig", pos);
    let nbt = s.ok(json!({"op":"entity.data", "entity":id, "as":"snbt"}));
    let (_, world, entities) = &mut s.levels[0];
    entities.sync_chunk_entities(world);
    world.unload_test_column(IVec2::X);
    entities.sync_chunk_entities(world);
    assert!(entities.mobs.is_empty());
    world.load_test_column(IVec2::X, 59);
    // The command runs before the next normal entity sync.
    s.no(json!({"op":"entity.summon", "level":HERE, "pos":pos, "type":"pig", "data":nbt}), "duplicate UUIDs");
    assert_eq!(s.get(&id)["pos"], json!(pos));
    assert_eq!(s.entities().mobs.len(), 1);
}

#[test]
fn data_written_back_changes_nothing() {
    let mut s = Scene::new("w-data");
    let sword = r#"{Slot:0b,id:"minecraft:diamond_sword",count:1,components:{"minecraft:damage":5,"minecraft:enchantments":{"minecraft:sharpness":3},"minecraft:custom_name":"Stinger"}}"#;
    let shulker = r#"{Slot:26b,id:"minecraft:shulker_box",count:1,components:{"minecraft:container":[{slot:2,item:{id:"minecraft:stone",count:64}}]}}"#;
    let blocks = [
        ("chest", format!("{{Items:[{sword},{shulker}],CustomName:\"Loot\"}}")),
        (
            "oak_sign",
            r#"{front_text:{messages:["a","","{\"b\"}","d"],color:"red",has_glowing_text:1b},is_waxed:1b}"#.into(),
        ),
        ("spawner", r#"{SpawnData:{entity:{id:"minecraft:cave_spider"}}}"#.into()),
        ("hopper", r#"{Items:[{Slot:4b,id:"minecraft:iron_ore",count:3}],TransferCooldown:5}"#.into()),
    ];
    for (x, (block, data)) in blocks.iter().enumerate() {
        let (a, b) = ([x as i32 * 2, 60, 8], [x as i32 * 2, 60, 12]);
        let set = json!({"op": "world.set_block", "level": HERE, "pos": a, "block": block, "data": data});
        assert_eq!(s.ok(set), true, "{block}");
        for form in ["json", "snbt"] {
            let read = |pos| json!({"op": "world.block_data", "level": HERE, "pos": pos, "as": form});
            let write = |pos, data| json!({"op": "world.set_block_data", "level": HERE, "pos": pos, "data": data});
            let shown = s.ok(read(a));
            assert_eq!(shown.is_string(), form == "snbt", "{block}");
            assert_eq!(s.ok(write(a, shown.clone())), false, "{block} as {form}");
            assert_eq!(s.ok(read(a)), shown, "{block} as {form}");
            // The same on a new block of the kind, but for its place.
            s.put(b, "air");
            s.put(b, block);
            assert_eq!(s.ok(write(b, shown.clone())), true, "{block} as {form}");
            let place = |v: Value| v.to_string().replace("z:12", "z:8").replace("\"z\":12", "\"z\":8");
            assert_eq!(place(s.ok(read(b))), shown.to_string(), "{block} as {form}");
        }
    }
    // What is there says what was put in.
    let chest = s.ok(json!({"op": "world.block_data", "level": HERE, "pos": [0, 60, 8]}));
    assert_eq!(chest["Items"][0]["components"]["minecraft:enchantments"]["minecraft:sharpness"], 3);
    let spawner = s.ok(json!({"op": "world.block_data", "level": HERE, "pos": [4, 60, 8]}));
    assert_eq!(spawner["SpawnData"]["entity"]["id"], "minecraft:cave_spider");

    let zombie = r#"{equipment:{mainhand:{id:"minecraft:iron_sword",count:1,components:{"minecraft:damage":7}},head:{id:"minecraft:golden_helmet",count:1}},CustomName:"Bob",Tags:["a","b"],Health:7.5f,PersistenceRequired:1b,active_effects:[{id:"minecraft:speed",duration:200,amplifier:1b}]}"#;
    let horse = r#"{Tame:1b,Variant:3,Temper:10,Age:0,equipment:{saddle:{id:"minecraft:saddle",count:1}},attributes:[{id:"minecraft:movement_speed",base:0.3d}]}"#;
    for (kind, data) in [("zombie", zombie), ("horse", horse), ("villager", "{}"), ("creeper", "{powered:1b}")] {
        let summon = json!({"op": "entity.summon", "level": HERE, "pos": [5.25, 60, 20.5], "type": kind, "data": data});
        let id = s.ok(summon.clone());
        for form in ["json", "snbt"] {
            let read = |id: &Value| json!({"op": "entity.data", "entity": id, "as": form});
            let shown = s.ok(read(&id));
            let write = json!({"op": "entity.merge_data", "entity": id, "data": shown});
            assert_eq!(s.ok(write), false, "{kind} as {form}");
            assert_eq!(s.ok(read(&id)), shown, "{kind} as {form}");
            // SNBT preserves the UUID's int-array type. A copy must leave
            // out that identity while the first mob is still in the level.
            if form == "snbt" {
                s.no(with(&summon, "data", shown.clone()), "duplicate UUIDs");
            }
            let mut copy = data::read(&shown).unwrap();
            assert!(copy.remove("UUID").is_some());
            let twin = s.ok(with(&summon, "data", data::show(copy, form == "snbt")));
            let mut same = s.ok(json!({"op": "entity.data", "entity": twin}));
            let mut first = s.ok(json!({"op": "entity.data", "entity": id}));
            for v in [&mut same, &mut first] {
                v.as_object_mut().unwrap().remove("UUID");
            }
            assert_eq!(same, first, "{kind} as {form}");
            assert_ne!(twin, id);
        }
    }
}

/// Too much data at once is an error, in something a player filled as well,
/// and never the end of the mod.
#[test]
fn data_is_bounded() {
    let mut s = Scene::new("w-muchdata");
    s.put([0, 60, 0], "chest");
    let boxes = |boxes: usize, lines: usize| {
        let sword = |slot: usize| {
            json!({"slot": slot, "item": {"id": "minecraft:iron_sword", "count": 1, "components": {
                "minecraft:damage": slot, "minecraft:lore": vec!["a"; lines]}}})
        };
        let held: Vec<Value> = (0..27).map(sword).collect();
        let shulker = |slot: usize| json!({"Slot": slot, "id": "minecraft:shulker_box", "count": 1, "components": {"minecraft:container": held}});
        json!({"Items": (0..boxes).map(shulker).collect::<Vec<_>>()})
    };
    let read = json!({"op": "world.block_data", "level": HERE, "pos": [0, 60, 0]});
    let write = json!({"op": "world.set_block_data", "level": HERE, "pos": [0, 60, 0]});
    // About as much as goes, changed as a whole.
    assert_eq!(s.ok(with(&write, "data", boxes(20, 18))), true);
    let most = s.ok(with(&read, "as", json!("snbt")));
    let weight = crate::mods::values::weight(&s.ok(read.clone()));
    assert!(weight > limits::DATA_WRITTEN * 9 / 10 && weight <= limits::DATA_WRITTEN, "{weight}");
    assert_eq!(s.ok(with(&write, "data", boxes(20, 17))), true);
    assert_eq!(s.ok(with(&write, "data", most)), true);
    s.no(with(&write, "data", boxes(27, 18)), "\"data\": that is");
    let barrel =
        json!({"op": "world.set_block", "level": HERE, "pos": [2, 60, 0], "block": "barrel", "data": boxes(27, 18)});
    s.no(barrel, "\"data\": that is");
    // More than can be written, and more than can be read.
    s.set_data([0, 60, 0], &boxes(27, 18));
    s.ok(read.clone());
    s.no(with(&write, "data", json!({"CustomName": "Box"})), "can be changed");
    s.set_data([0, 60, 0], &boxes(27, 90));
    s.no(read, "is the most to read");
    let heavy = json!({"id": "stone", "components": {"minecraft:lore": vec!["a"; limits::DATA_WRITTEN as usize]}});
    let drop = json!({"op": "world.drop_item", "level": HERE, "pos": [0, 62, 0], "item": heavy});
    s.no(drop, "\"item\": that is");
}

#[test]
fn data_that_is_wrong_changes_nothing() {
    let mut s = Scene::new("w-baddata");
    s.put([0, 60, 0], "chest");
    s.put([1, 60, 0], "stone");
    s.put([2, 60, 0], "spawner");
    let write = json!({"op": "world.set_block_data", "level": HERE, "pos": [0, 60, 0],
        "data": {"Items": [{"Slot": 0, "id": "minecraft:apple", "count": 2}], "CustomName": "Box"}});
    assert_eq!(s.ok(write.clone()), true);
    let read = json!({"op": "world.block_data", "level": HERE, "pos": [0, 60, 0]});
    let before = s.ok(read.clone());
    assert_eq!(s.ok(with(&read, "pos", json!([1, 60, 0]))), Value::Null);
    let deep = format!("{{a:{}1{}}}", "[".repeat(400), "]".repeat(400));
    for (bad, says) in [
        (json!(null), "\"data\""),
        (json!(5), "\"data\""),
        (json!([1]), "\"data\""),
        (json!("{"), "\"data\": isn't valid SNBT"),
        (json!("[1,2]"), "\"data\": must be an SNBT compound"),
        (json!(deep), "\"data\""),
        (json!("{a:".repeat(100_000)), "\"data\""),
    ] {
        s.no(with(&write, "data", bad), says);
    }
    let wide: serde_json::Map<String, Value> = (0..2000).map(|i| (format!("k{i}"), json!(i))).collect();
    s.no(with(&write, "data", wide.into()), "too many keys");
    s.no(with(&write, "pos", json!([1, 60, 0])), "\"pos\": the block there keeps no data");
    s.no(
        with(&with(&write, "pos", json!([2, 60, 0])), "data", json!({"SpawnData": {"entity": {"id": "no"}}})),
        "\"data\"",
    );
    s.no(with(&read, "as", json!("xml")), "\"as\"");
    assert_eq!(s.ok(read.clone()), before);
    // Null takes a key away, and unknown keys and items aren't kept.
    assert_eq!(s.ok(with(&write, "data", json!({"CustomName": null, "Odd": 1}))), true);
    assert_eq!(s.ok(read.clone()).get("CustomName"), None);
    assert_eq!(
        s.ok(with(
            &write,
            "data",
            json!({"Items": [{"Slot": 200, "id": "minecraft:apple", "count": 1},
        {"Slot": 1, "id": "minecraft:no_such", "count": 1}, {"Slot": 2, "id": "stone", "count": 999}]})
        )),
        true
    );
    s.ok(read);

    let id = s.summon("minecraft:pig", [3.5, 60.0, 3.5]);
    let merge = json!({"op": "entity.merge_data", "entity": id, "data": {"Health": 3, "NoAI": true}});
    assert_eq!(s.ok(merge.clone()), true);
    assert_eq!(s.get(&id)["health"], 3.0);
    assert_eq!(s.ok(with(&merge, "data", json!({"Pos": [7.5, 60, 7.5]}))), true);
    assert_eq!(s.get(&id)["pos"], json!([7.5, 60.0, 7.5]));
    for (pos, says) in [
        (json!([9e9, 60, 0]), "\"data\": that is outside the world"),
        (json!([200, 60, 0]), "\"data\": that place isn't loaded"),
        (json!([1, 2]), "\"data\": its Pos"),
        (json!("here"), "\"data\": its Pos"),
    ] {
        s.no(with(&merge, "data", json!({"Pos": pos})), says);
    }
    s.no(with(&merge, "data", json!("{Pos:[NaNd,0d,0d]}")), "\"data\"");
    assert_eq!(s.get(&id)["pos"], json!([7.5, 60.0, 7.5]));
    s.no(with(&merge, "entity", json!(offline_uuid("Alex"))), "\"entity\": a player's data can't be changed");
    assert_eq!(s.ok(json!({"op": "entity.data", "entity": offline_uuid("Alex")}))["Pos"], json!([4.5, 61.0, 0.5]));
}

#[test]
fn a_place_tells_its_biome_light_and_height() {
    let mut s = Scene::new("w-place");
    let at = |op: &str, pos: Value| json!({"op": op, "level": HERE, "pos": pos});
    assert!(s.ok(at("world.biome", json!([0, 60, 0]))).as_str().unwrap().starts_with("minecraft:"));
    let light = s.ok(at("world.light", json!([0, 61, 0])));
    assert_eq!((&light["block"], &light["sky"]), (&json!(0), &json!(15)));
    assert!(light["now"].as_u64().is_some());
    s.put([0, 60, 0], "glowstone");
    assert_eq!(s.ok(at("world.light", json!([0, 61, 0])))["block"], 14);
    let height = json!({"op": "world.height", "level": HERE, "x": 5, "z": 5});
    assert_eq!(s.ok(height.clone()), 60);
    s.put([5, 70, 5], "oak_leaves");
    s.put([5, 72, 5], "short_grass");
    let map = |m: &str| with(&height, "map", json!(m));
    assert_eq!(s.ok(map("motion_blocking")), 71);
    assert_eq!(s.ok(map("motion_blocking_no_leaves")), 60);
    assert_eq!(s.ok(map("world_surface")), 73);
    assert_eq!(s.ok(map("ocean_floor")), 71);
    // World operations and `/execute positioned over` share Level.getHeight.
    let p = IVec3::new(5, 70, 5);
    s.world().set_block(p, Block::LEAVES.with_water(true));
    assert_eq!(s.ok(map("motion_blocking_no_leaves")), 71);
    s.world().set_block(p, Block::WATER);
    assert_eq!(s.ok(map("motion_blocking")), 71);
    assert_eq!(s.ok(map("ocean_floor")), 60);
    s.world().set_block(p, crate::world::overworld_blocks::snow_layer(8));
    assert_eq!(s.ok(map("motion_blocking")), 60);
    assert_eq!(s.ok(map("ocean_floor")), 60);
    s.no(map("roof"), "\"map\"");
    s.no(with(&height, "x", json!(1000)), "isn't loaded");
    s.no(with(&height, "x", json!(i32::MIN)), "\"x\": that is outside");
    s.no(with(&height, "z", json!(1.5)), "\"z\"");
    s.no(at("world.biome", json!([0, 999, 0])), "\"pos\"");
    s.no(at("world.light", json!([500, 60, 0])), "\"pos\": that place isn't loaded");

    let loaded = |level: &str, pos: Value| json!({"op": "world.is_loaded", "level": level, "pos": pos});
    for (level, pos, is) in [
        (HERE, json!([0, 60, 0]), true),
        (NETHER, json!([0, 60, 0]), true),
        ("minecraft:the_end", json!([0, 60, 0]), false),
        (HERE, json!([64, 60, 0]), false),
        (HERE, json!([0, 320, 0]), false),
        (HERE, json!([i32::MIN, 0, i32::MIN]), false),
    ] {
        assert_eq!(s.ok(loaded(level, pos.clone())), is, "{level} {pos}");
    }
    s.no(loaded(HERE, json!("here")), "\"pos\"");
}

#[test]
fn a_ray_meets_the_nearest_thing() {
    let mut s = Scene::new("w-ray");
    s.put([10, 65, 0], "stone");
    s.put([6, 65, 0], "water");
    let ray = json!({"op": "world.raycast", "level": HERE, "from": [0.5, 65.5, 0.5], "direction": [1e-200, 0, 0]});
    let hit = s.ok(ray.clone());
    assert_eq!((&hit["hit"], &hit["pos"], &hit["face"]), (&json!("block"), &json!([10, 65, 0]), &json!("west")));
    assert_eq!((&hit["block"]["id"], &hit["distance"]), (&json!("minecraft:stone"), &json!(9.5)));
    assert_eq!(hit["point"], json!([10.0, 65.5, 0.5]));
    assert_eq!(s.ok(with(&ray, "fluids", json!(true)))["pos"], json!([6, 65, 0]));
    assert_eq!(s.ok(with(&ray, "distance", json!(9))), Value::Null);
    assert_eq!(s.ok(with(&ray, "distance", json!(0))), Value::Null);

    let pig = s.summon("pig", [4.5, 65.0, 0.5]);
    let cow = s.summon("cow", [7.5, 65.0, 0.5]);
    let seen = with(&ray, "entities", json!(true));
    let hit = s.ok(seen.clone());
    assert_eq!((&hit["hit"], &hit["entity"], &hit["type"]), (&json!("entity"), &json!(pig), &json!("minecraft:pig")));
    assert!((hit["distance"].as_f64().unwrap() - 3.55).abs() < 0.01, "{hit}");
    assert_eq!(s.ok(with(&seen, "ignore", json!([pig])))["entity"], json!(cow));
    assert_eq!(s.ok(with(&seen, "ignore", json!([pig, cow, GONE, "junk"])))["hit"], "block");
    // Players too, and not what is behind the wall.
    s.players[1].1.player.pos = DVec3::new(2.5, 64.5, 0.5);
    assert_eq!(s.ok(seen.clone())["entity"], json!(offline_uuid("Alex")));
    s.players[1].1.player.pos = DVec3::new(12.5, 64.5, 0.5);
    assert_eq!(s.ok(with(&seen, "ignore", json!([pig, cow])))["hit"], "block");

    // Off the edge of what is loaded it says so, unless it is met first.
    let away = with(&with(&ray, "direction", json!([0, 0, 5])), "distance", json!(256));
    s.no(away.clone(), "leaves the loaded chunks");
    s.put([0, 65, 60], "stone");
    assert_eq!(s.ok(away)["pos"], json!([0, 65, 60]));
    // Into the ground, from inside a block, and up into the empty sky.
    let down = s.ok(with(&ray, "direction", json!([0, -3, 0])));
    assert_eq!((&down["pos"], &down["face"]), (&json!([0, 59, 0]), &json!("up")));
    let inside = s.ok(with(&ray, "from", json!([10.5, 65.5, 0.5])));
    assert_eq!((&inside["face"], &inside["distance"]), (&json!(null), &json!(0.0)));
    assert_eq!(s.ok(with(&with(&ray, "direction", json!([0, 1, 0])), "distance", json!(256))), Value::Null);
    for (name, bad) in [
        ("from", json!([0, 0])),
        ("from", json!([1e30, 0, 0])),
        ("from", json!([500, 60, 0])),
        ("direction", json!([0, 0, 0])),
        ("direction", json!("up")),
        ("distance", json!(256.5)),
        ("distance", json!(-1)),
        ("distance", json!("far")),
        ("fluids", json!(1)),
        ("ignore", json!([1])),
        ("ignore", json!(vec![GONE; 17])),
    ] {
        s.no(with(&seen, name, bad), &format!("\"{name}\""));
    }
}

#[test]
fn a_blast_waits_for_the_game_and_items_drop() {
    let mut s = Scene::new("w-blast");
    let blast = json!({"op": "world.explode", "level": HERE, "pos": [0.5, 60, 0.5], "power": 4});
    assert_eq!(s.ok(with(&blast, "by", json!(offline_uuid("Alex")))), Value::Null);
    let [Output::Explode(b)] = &s.outputs[..] else { panic!("{:?}", s.outputs) };
    assert_eq!((b.power, b.fire, b.breaks_blocks, &*b.asked_by), (4.0, false, true, "puppet"));
    assert_eq!(b.by, Some(crate::entity::trident::Owner::Player(PlayerId(2))));
    for (name, bad) in [
        ("power", json!(16.5)),
        ("power", json!(-1)),
        ("power", json!(null)),
        ("power", json!(1e39)),
        ("pos", json!([500, 60, 0])),
        ("fire", json!("yes")),
        ("break_blocks", json!(0)),
        ("by", json!(GONE)),
    ] {
        s.no(with(&blast, name, bad), &format!("\"{name}\""));
    }
    assert_eq!(s.outputs.len(), 1, "a refused one doesn't go off");

    let drop = json!({"op": "world.drop_item", "level": HERE, "pos": [3.5, 62, 3.5],
        "item": {"id": "minecraft:diamond", "count": 3}, "velocity": [0, 0.5, 0]});
    let id = s.ok(drop.clone());
    let item = s.get(id.as_str().unwrap());
    assert_eq!((&item["type"], &item["velocity"]), (&json!("minecraft:item"), &json!([0.0, 0.5, 0.0])));
    assert_eq!((&item["age"], &item["health"]), (&json!(0), &json!(null)));
    let data = s.ok(json!({"op": "entity.data", "entity": id}));
    assert_eq!(data["Item"], json!({"id": "minecraft:diamond", "count": 3}));
    assert_eq!(data["PickupDelay"], 10);
    let never = s.ok(with(&drop, "pickup_delay", json!(32_767)));
    assert_eq!(s.ok(json!({"op": "entity.data", "entity": never}))["PickupDelay"], 32_767);
    for (name, bad) in [
        ("item", json!(null)),
        ("item", json!({"id": "minecraft:diamond", "count": 0})),
        ("item", json!("minecraft:nothing")),
        ("velocity", json!([11, 0, 0])),
        ("velocity", json!([0, 0])),
        ("pickup_delay", json!(-1)),
        ("pickup_delay", json!(40_000)),
        ("pos", json!([0, 60, -500])),
    ] {
        s.no(with(&drop, name, bad), &format!("\"{name}\""));
    }
    assert_eq!(s.entities().items.len(), 2);
}

#[test]
fn blocks_are_found_in_a_bounded_box() {
    let mut s = Scene::new("w-find");
    s.put([3, 65, 3], "oak_log");
    s.put([3, 66, 3], "birch_log[axis=x]");
    s.put([4, 65, 5], "gold_block");
    let find = json!({"op": "world.find_blocks", "level": HERE, "from": [10, 70, 10], "to": [-10, 61, -10],
        "block": "#minecraft:logs"});
    assert_eq!(s.ok(find.clone()), json!([[3, 65, 3], [3, 66, 3]]));
    assert_eq!(s.ok(with(&find, "limit", json!(1))), json!([[3, 65, 3]]));
    assert_eq!(s.ok(with(&find, "block", json!(["gold_block", "birch_log[axis=x]"]))), json!([[3, 66, 3], [4, 65, 5]]));
    assert_eq!(s.ok(with(&find, "block", json!("birch_log[axis=y]"))), json!([]));
    // The largest box, with every kind and place it can have.
    let kinds: Vec<&str> = std::iter::repeat_n("minecraft:air", limits::FIND_KINDS).collect();
    let large = json!({"op": "world.find_blocks", "level": HERE, "from": [-32, 0, -32], "to": [31, 63, 31],
        "block": kinds, "limit": limits::FIND_FOUND});
    assert_eq!(limits::FIND_BLOCKS, 64 * 64 * 64);
    assert_eq!(s.ok(large.clone()).as_array().unwrap().len(), limits::FIND_FOUND as usize);
    s.no(with(&large, "to", json!([31, 64, 31])), "is the most");
    for (name, bad) in [
        ("block", json!([])),
        ("block", json!(vec!["stone"; limits::FIND_KINDS + 1])),
        ("block", json!([["stone"]])),
        ("block", json!("#nothing_like_it")),
        ("limit", json!(0)),
        ("limit", json!(limits::FIND_FOUND + 1)),
        ("from", json!([10, 500, 10])),
        ("to", json!([90, 61, 0])),
    ] {
        s.no(with(&find, name, bad.clone()), &format!("\"{name}\""));
    }
}

// entity

#[test]
fn an_entity_tells_what_a_mod_needs() {
    let mut s = Scene::new("e-get");
    let zombie = s.ok(json!({"op": "entity.summon", "level": HERE, "pos": [2.5, 60, 2.5], "type": "minecraft:zombie",
        "rotation": [90, 10], "data": {"CustomName": "Bob", "Tags": ["boss"]}}));
    let zombie = zombie.as_str().unwrap().to_owned();
    let cart = s.summon("pig", [2.5, 60.0, 5.5]);
    assert_eq!(s.ok(json!({"op": "entity.ride", "entity": zombie, "vehicle": cart})), true);
    let told = s.get(&zombie);
    let keys: Vec<&String> = told.as_object().unwrap().keys().collect();
    let mut wanted = [
        "uuid",
        "type",
        "base",
        "name",
        "level",
        "pos",
        "rotation",
        "velocity",
        "health",
        "max_health",
        "on_ground",
        "tags",
        "age",
        "passengers",
        "vehicle",
    ];
    wanted.sort_unstable();
    let mut keys: Vec<&str> = keys.into_iter().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, wanted);
    for (key, is) in [
        ("uuid", json!(zombie)),
        ("type", json!("minecraft:zombie")),
        ("base", json!(null)),
        ("name", json!("Bob")),
        ("level", json!(HERE)),
        ("health", json!(20.0)),
        ("max_health", json!(20.0)),
        ("tags", json!(["boss"])),
        ("age", json!(null)),
        ("passengers", json!([])),
        ("vehicle", json!(cart)),
    ] {
        assert_eq!(told[key], is, "{key}");
    }
    assert!((told["rotation"][0].as_f64().unwrap() - 90.0).abs() < 1e-3, "{told}");
    let pig = s.get(&cart);
    assert_eq!((&pig["passengers"], &pig["age"], &pig["name"]), (&json!([zombie]), &json!(0), &json!("Pig")));

    let alex = s.get(&offline_uuid("Alex"));
    assert_eq!(
        (&alex["type"], &alex["name"], &alex["level"]),
        (&json!("minecraft:player"), &json!("Alex"), &json!(HERE))
    );
    assert_eq!((&alex["pos"], &alex["health"]), (&json!([4.5, 61.0, 0.5]), &json!(20.0)));
    assert_eq!(s.get(&offline_uuid("Alex").to_uppercase())["name"], "Alex");
    for bad in [json!(GONE), json!("junk"), json!(null), json!(5), json!("é".repeat(18)), json!("0".repeat(5000))] {
        s.no(json!({"op": "entity.get", "entity": bad}), "\"entity\"");
    }
}

#[test]
fn entities_are_found_by_what_they_are_and_where() {
    let mut s = Scene::new("e-find");
    let zombie = s.summon("zombie", [10.5, 60.0, 0.5]);
    let husk = s.summon("husk", [20.5, 60.0, 0.5]);
    let cow = s.summon("cow", [-5.5, 60.0, 0.5]);
    s.ok(json!({"op": "entity.tag", "entity": cow, "tag": "mine"}));
    let find = json!({"op": "entity.find", "level": HERE});
    let mut ids = |request: Value| -> Vec<String> {
        s.ok(request).as_array().unwrap().iter().map(|e| e["uuid"].as_str().unwrap().to_owned()).collect()
    };
    let (host, alex) = (offline_uuid("Host"), offline_uuid("Alex"));
    assert_eq!(ids(find.clone()), [&host, &alex, &zombie, &husk, &cow].map(String::clone));
    assert_eq!(ids(with(&find, "level", json!(NETHER))), [""; 0]);
    assert_eq!(ids(with(&find, "type", json!("zombie"))), [zombie.as_str()]);
    assert_eq!(ids(with(&find, "type", json!("#minecraft:undead"))), [zombie.clone(), husk.clone()]);
    assert_eq!(ids(with(&find, "type", json!(["cow", "minecraft:player"]))), [&host, &alex, &cow].map(String::clone));
    assert_eq!(ids(with(&find, "tag", json!("mine"))), [cow.as_str()]);
    assert_eq!(ids(with(&find, "limit", json!(2))).len(), 2);
    let near = with(&find, "center", json!([20, 60, 0]));
    assert_eq!(ids(near.clone())[..2], [husk.clone(), zombie.clone()]);
    assert_eq!(ids(with(&near, "sort", json!("furthest")))[0], cow);
    assert_eq!(ids(with(&near, "sort", json!("none")))[0], host);
    assert_eq!(ids(with(&near, "radius", json!(10))), [husk.clone(), zombie.clone()]);
    assert_eq!(ids(with(&near, "radius", json!(0))), [""; 0]);
    let boxed = with(&with(&find, "from", json!([12, 70, 5])), "to", json!([9, 50, -5]));
    assert_eq!(ids(boxed), [zombie.as_str()]);
    // The dead aren't found.
    s.ok(json!({"op": "entity.hurt", "entity": cow, "amount": 1000}));
    assert_eq!(s.ok(with(&find, "type", json!("cow"))), json!([]));
    for (name, bad) in [
        ("level", json!("minecraft:the_end")),
        ("type", json!("minecraft:nothing")),
        ("type", json!("#minecraft:nothing")),
        ("type", json!("Not An Id")),
        ("type", json!([])),
        ("type", json!([3])),
        ("type", json!(vec!["pig"; 65])),
        ("tag", json!(3)),
        ("radius", json!(5)),
        ("from", json!([0, 0, 0])),
        ("limit", json!(0)),
        ("limit", json!(limits::FOUND_ENTITIES + 1)),
        ("sort", json!("nearest")),
    ] {
        let says = match name {
            "level" => "isn't loaded".into(),
            "radius" | "sort" => "\"center\"".into(),
            "from" => "\"to\"".into(),
            name => format!("\"{name}\""),
        };
        s.no(with(&find, name, bad), &says);
    }
    s.no(with(&near, "radius", json!(-1)), "\"radius\"");
    s.no(with(&near, "sort", json!("random")), "\"sort\"");
    s.no(with(&near, "center", json!(["a", 0, 0])), "\"center\"");
}

#[test]
fn objects_found_in_another_level_can_be_changed_by_uuid() {
    let mut s = Scene::new("e-objects");
    let kinds = ["falling_block", "fireball", "splash_potion", "area_effect_cloud"];
    for (i, kind) in kinds.iter().enumerate() {
        let command = format!("summon {kind} {}.5 70 8.5", 8 + i);
        let ran = s.ok(json!({"op": "command.run", "command": command, "at": {"level": NETHER}}));
        assert_eq!(ran["result"], 1, "{ran}");
    }
    let find = json!({"op": "entity.find", "level": NETHER, "center": [8.5, 70, 8.5], "radius": 3});
    assert_eq!(s.ok(with(&find, "level", json!(HERE))), json!([]));
    let found = s.ok(find.clone());
    let objects = found.as_array().unwrap();
    assert_eq!(objects.len(), kinds.len());
    for (object, kind) in objects.iter().zip(kinds) {
        let id = object["uuid"].as_str().unwrap();
        assert_eq!(object["type"], format!("minecraft:{kind}"));
        assert_eq!(object["level"], NETHER);
        assert_eq!(s.get(id), *object);
        assert_eq!(s.ok(json!({"op": "entity.tag", "entity": id, "tag": "found"})), true);
        if kind == "area_effect_cloud" {
            assert!(object["velocity"].is_null());
            s.no(json!({"op": "entity.velocity", "entity": id, "add": [0, 1, 0]}), "has no velocity");
            assert_eq!(s.ok(json!({"op": "entity.merge_data", "entity": id, "data": {"Duration": 80}})), true);
            assert_eq!(s.ok(json!({"op": "entity.data", "entity": id}))["Duration"], 80);
        } else {
            let velocity = json!([0.25, -0.5, 0.125]);
            assert_eq!(s.ok(json!({"op": "entity.velocity", "entity": id, "velocity": velocity})), velocity);
            assert_eq!(s.get(id)["velocity"], velocity);
            assert_eq!(s.ok(json!({"op": "entity.data", "entity": id}))["Motion"], velocity);
        }
    }
    assert_eq!(s.ok(with(&find, "tag", json!("found"))).as_array().unwrap().len(), kinds.len());
    let block = objects[0]["uuid"].as_str().unwrap();
    let to = json!([10.5, 71.0, 3.5]);
    assert_eq!(s.ok(json!({"op": "entity.teleport", "entity": block, "pos": to})), Value::Null);
    let world = &mut s.levels[1].1;
    let saved = (world.falling_to_string(), world.falling_motion_to_string());
    world.load_falling_with_motion(&saved.0, &saved.1);
    let restored = s.get(block);
    assert_eq!(restored["pos"], to);
    assert_eq!(restored["velocity"], json!([0.25, -0.5, 0.125]));
    assert_eq!(restored["tags"], json!(["found"]));
    s.ok(json!({"op": "entity.remove", "entity": block}));
    s.no(json!({"op": "entity.get", "entity": block}), "no loaded entity");
    assert!(s.levels[1].1.falling_blocks().is_empty());
}

#[test]
fn duplicate_object_uuids_are_resolved_in_selector_level_order() {
    let mut s = Scene::new("e-level-order");
    let id = "5d14e7df-1819-42c8-b952-21d5a551c2b9";
    for (level, kind) in [(NETHER, "snowball"), (HERE, "falling_block")] {
        let command = format!("summon {kind} 8 70 8 {{UUID:'{id}'}}");
        let ran = s.ok(json!({"op": "command.run", "command": command, "at": {"level": level}}));
        assert_eq!(ran["result"], 1, "{ran}");
    }
    // The last level opened is appended, even when it comes first in selectors.
    s.levels.swap(0, 1);
    let ran = s.ok(json!({"op": "command.run", "command": format!("tag {id} add chosen")}));
    assert_eq!(ran["result"], 1, "{ran}");
    assert_eq!(s.get(id)["tags"], json!(["chosen"]));
    assert_eq!(s.get(id)["level"], HERE);
    s.ok(json!({"op": "entity.remove", "entity": id}));
    assert_eq!(s.get(id)["level"], NETHER);
}

#[test]
fn a_mob_is_summoned_and_removed() {
    let mut s = Scene::new("e-summon");
    let summon = json!({"op": "entity.summon", "level": NETHER, "pos": [0.5, 60, 0.5], "type": "zombie"});
    let id = s.ok(summon.clone());
    let id = id.as_str().unwrap();
    assert_eq!(s.get(id)["level"], NETHER);
    assert_eq!(s.ok(with(&summon, "type", json!("lightning_bolt"))), Value::Null);
    for (name, bad) in [
        ("type", json!("minecraft:nothing")),
        ("type", json!("player")),
        ("type", json!("item")),
        ("type", json!("no_mod:thing")),
        ("type", json!("Zombie!")),
        ("type", json!(null)),
        ("pos", json!([0, 60, 900])),
        ("pos", json!([1e9, 60, 0])),
        ("rotation", json!([0, 91])),
        ("rotation", json!([0])),
        ("rotation", json!("north")),
        ("data", json!("{")),
        ("data", json!(7)),
    ] {
        s.no(with(&summon, name, bad), &format!("\"{name}\""));
    }
    assert_eq!(s.levels[1].2.mobs.len(), 1);
    assert_eq!(s.ok(json!({"op": "entity.remove", "entity": id})), Value::Null);
    assert_eq!(s.levels[1].2.mobs.len(), 0);
    assert!(s.levels[1].2.items.is_empty(), "it didn't die");
    s.no(json!({"op": "entity.remove", "entity": id}), "\"entity\"");
    s.no(json!({"op": "entity.remove", "entity": offline_uuid("Host")}), "\"entity\": a player can't be removed");
    // A ridden pig goes, and its rider stands.
    let pig = s.summon("pig", [0.5, 60.0, 0.5]);
    s.ok(json!({"op": "entity.ride", "entity": offline_uuid("Alex"), "vehicle": pig}));
    s.ok(json!({"op": "entity.remove", "entity": pig}));
    assert_eq!(s.get(&offline_uuid("Alex"))["vehicle"], Value::Null);

    // A level takes only so many.
    let here = with(&summon, "level", json!(HERE));
    let entities = s.entities();
    while entities.mobs.len() < limits::ENTITIES {
        entities.spawn(crate::entity::MobKind::Bat, DVec3::new(0.5, 100.0, 0.5));
    }
    s.no(here, "can add no more");
    let drop = json!({"op": "world.drop_item", "level": HERE, "pos": [0, 60, 0], "item": "stone"});
    s.no(drop, "can add no more");
    // What has no room on the ground either is left.
    s.players[1].1.inventory.slots = [Some(Stack::new(Item::STICK, 64)); 36];
    let give =
        json!({"op": "player.give", "player": offline_uuid("Alex"), "item": "stone", "count": 320, "drop": true});
    assert_eq!(s.ok(give.clone()), json!({"given": 0, "dropped": 0, "left": 320}));
    while s.entities().targets().count() > limits::ENTITIES - 2 {
        s.entities().mobs.pop();
    }
    assert_eq!(s.ok(give), json!({"given": 0, "dropped": 128, "left": 192}));
    // With the level full, the longest answer still leaves the mod running.
    let all = s.ok(json!({"op": "entity.find", "level": HERE, "center": [0, 60, 0], "limit": limits::FOUND_ENTITIES}));
    assert_eq!(all.as_array().unwrap().len(), limits::FOUND_ENTITIES as usize);
}

#[test]
fn things_move_and_turn() {
    let mut s = Scene::new("e-move");
    let pig = s.summon("pig", [0.5, 60.0, 0.5]);
    let alex = offline_uuid("Alex");
    for id in [&pig, &alex] {
        let tp = json!({"op": "entity.teleport", "entity": id, "pos": [9.5, 64, -3.5], "rotation": [450, -30]});
        assert_eq!(s.ok(tp.clone()), Value::Null);
        let there = s.get(id);
        assert_eq!(there["pos"], json!([9.5, 64.0, -3.5]));
        assert!((there["rotation"][0].as_f64().unwrap() - 90.0).abs() < 1e-3, "{there}");
        for (name, bad) in [
            ("pos", json!([1e9, 60, 0])),
            ("pos", json!([0, 2e7, 0])),
            ("pos", json!(null)),
            ("rotation", json!([0, 90.5])),
            ("rotation", json!([1e9, 0])),
            ("level", json!("nowhere")),
        ] {
            s.no(with(&tp, name, bad), &format!("\"{name}\""));
        }
        let push = json!({"op": "entity.velocity", "entity": id});
        assert_eq!(s.ok(with(&push, "velocity", json!([0.25, 0.5, 0]))), json!([0.25, 0.5, 0.0]));
        assert_eq!(s.ok(with(&push, "add", json!([0, 10, -1]))), json!([0.25, 10.0, -1.0]), "at most 10");
        assert_eq!(s.ok(push.clone()), json!([0.25, 10.0, -1.0]));
        assert_eq!(s.get(id)["velocity"], json!([0.25, 10.0, -1.0]));
        s.no(with(&push, "velocity", json!([0, 10.1, 0])), "\"velocity\"");
        s.no(with(&push, "add", json!([0, "up", 0])), "\"add\"");
        s.no(with(&with(&push, "add", json!([0, 0, 0])), "velocity", json!([0, 0, 0])), "not both");
    }
    let tp = json!({"op": "entity.teleport", "entity": pig, "pos": [0, 60, 0], "level": NETHER});
    s.no(tp.clone(), "\"level\": only a player");
    s.no(with(&with(&tp, "pos", json!([500, 60, 0])), "level", json!(HERE)), "\"pos\": that place isn't loaded");
    // A player goes to the other level when the game gets to it.
    s.outputs.clear();
    s.ok(with(&tp, "entity", json!(alex)));
    assert_eq!(s.outputs, [Output::Travel(PlayerId(2), Dimension::Nether, DVec3::new(0.0, 60.0, 0.0))]);
    let frame = json!({"op": "entity.summon", "level": HERE, "pos": [0, 60, 0], "type": "item_frame"});
    s.no(frame, "\"type\"");
}

#[test]
fn the_living_are_hurt_and_healed() {
    let mut s = Scene::new("e-hurt");
    let pig = s.summon("pig", [0.5, 60.0, 0.5]);
    let alex = offline_uuid("Alex");
    for (who, id, most) in [("the pig", &pig, 10.0), ("Alex", &alex, 20.0)] {
        let hurt = json!({"op": "entity.hurt", "entity": id, "amount": 4});
        assert_eq!(s.ok(hurt.clone()), true, "{who}");
        assert_eq!(s.get(id)["health"], most - 4.0);
        assert_eq!(s.ok(json!({"op": "entity.heal", "entity": id, "amount": 1.5})), most - 2.5);
        assert_eq!(s.ok(json!({"op": "entity.heal", "entity": id, "amount": 1e6})), most);
        for (name, bad) in [
            ("amount", json!(-1)),
            ("amount", json!(1e7)),
            ("amount", json!(null)),
            ("type", json!("minecraft:boredom")),
            ("by", json!(GONE)),
        ] {
            s.no(with(&hurt, name, bad), &format!("\"{name}\""));
        }
        s.no(json!({"op": "entity.heal", "entity": id, "amount": "lots"}), "\"amount\"");
    }
    assert!(s.outputs.contains(&Output::Hurt(PlayerId(2), false)));
    assert_eq!(s.ok(json!({"op": "entity.hurt", "entity": pig, "amount": 100, "type": "fall", "by": alex})), true);
    s.no(json!({"op": "entity.heal", "entity": pig, "amount": 1}), "\"entity\"");
    let item = s.ok(json!({"op": "world.drop_item", "level": HERE, "pos": [0, 60, 0], "item": "stone"}));
    s.no(json!({"op": "entity.heal", "entity": item, "amount": 1}), "\"entity\": only a living");
    s.no(json!({"op": "entity.effect", "entity": item, "effect": "speed"}), "\"entity\": only a living");
    s.no(json!({"op": "entity.attribute", "entity": item, "attribute": "scale"}), "\"entity\": it has no attribute");
}

#[test]
fn effects_attributes_and_tags_are_the_commands() {
    let mut s = Scene::new("e-living");
    let zombie = s.summon("zombie", [0.5, 60.0, 0.5]);
    let alex = offline_uuid("Alex");
    for id in [&zombie, &alex] {
        let speed = json!({"op": "entity.effect", "entity": id, "effect": "minecraft:speed", "ticks": 100});
        assert_eq!(s.ok(with(&speed, "amplifier", json!(2))), true);
        assert_eq!(s.ok(speed.clone()), false, "weaker");
        let clear = json!({"op": "entity.clear_effect", "entity": id, "effect": "speed"});
        assert_eq!((s.ok(clear.clone()), s.ok(clear.clone())), (json!(true), json!(false)));
        assert_eq!(s.ok(with(&without(&speed, "ticks"), "infinite", json!(true))), true);
        assert_eq!(s.ok(without(&clear, "effect")), true);
        for (name, bad) in [
            ("effect", json!("boredom")),
            ("ticks", json!(0)),
            ("ticks", json!(1u64 << 40)),
            ("amplifier", json!(256)),
            ("particles", json!("some")),
            ("infinite", json!(2)),
        ] {
            s.no(with(&speed, name, bad), &format!("\"{name}\""));
        }
        s.no(with(&clear, "effect", json!("boredom")), "\"effect\"");

        let read = json!({"op": "entity.attribute", "entity": id, "attribute": "minecraft:max_health"});
        assert_eq!(s.ok(read.clone()), json!({"value": 20.0, "base": 20.0, "default": 20.0, "modifiers": []}));
        let set = with(&read, "op", json!("entity.set_attribute"));
        assert_eq!(s.ok(with(&set, "base", json!(30)))["value"], 30.0);
        let add = |amount: f64| json!({"id": "my_mod:boost", "amount": amount, "operation": "add_value"});
        assert_eq!(s.ok(with(&set, "add", add(4.0)))["value"], 34.0);
        let now = s.ok(with(&set, "add", add(6.0)));
        assert_eq!((&now["value"], &now["modifiers"]), (&json!(36.0), &json!([add(6.0)])), "in the old one's place");
        assert_eq!(s.get(id)["max_health"], 36.0);
        assert_eq!(s.ok(with(&set, "remove", json!("my_mod:boost")))["value"], 30.0);
        assert_eq!(s.ok(with(&set, "reset", json!(true)))["value"], 20.0);
        for (name, bad) in [
            ("attribute", json!("minecraft:charm")),
            ("base", json!(1e7)),
            ("base", json!("high")),
            ("reset", json!("yes")),
            ("remove", json!("NOT AN ID")),
            ("remove", json!("")),
            ("add", json!(5)),
            ("add", json!({"id": "a:b", "amount": 1})),
            ("add", json!({"id": "a:b", "amount": 1, "operation": "square"})),
            ("add", json!({"id": "a:b", "amount": 1e9, "operation": "add_value"})),
            ("add", json!({"id": "x".repeat(300), "amount": 1, "operation": "add_value"})),
        ] {
            s.no(with(&set, name, bad), &format!("\"{name}\""));
        }
        s.no(with(&with(&set, "base", json!(1)), "reset", json!(true)), "not both");
        for i in 0..limits::MODIFIERS {
            s.ok(with(&set, "add", json!({"id": format!("my_mod:m{i}"), "amount": 0, "operation": "add_value"})));
        }
        s.no(with(&set, "add", add(1.0)), "\"add\": the attribute has 64");
        s.ok(with(&with(&set, "add", add(1.0)), "remove", json!("my_mod:m0")));

        let tag = json!({"op": "entity.tag", "entity": id, "tag": "a.b-c+D_1"});
        let untag = with(&tag, "op", json!("entity.untag"));
        assert_eq!((s.ok(tag.clone()), s.ok(tag.clone())), (json!(true), json!(false)));
        assert_eq!(s.get(id)["tags"], json!(["a.b-c+D_1"]));
        assert_eq!((s.ok(untag.clone()), s.ok(untag)), (json!(true), json!(false)));
        for bad in [json!(""), json!("a b"), json!("é"), json!("t".repeat(257)), json!(null), json!(["a"])] {
            s.no(with(&tag, "tag", bad), "\"tag\"");
        }
    }
    for i in 0..crate::entity::tags::MAX {
        s.ok(json!({"op": "entity.tag", "entity": zombie, "tag": format!("t{i}")}));
    }
    s.no(json!({"op": "entity.tag", "entity": zombie, "tag": "more"}), "\"entity\": it has 1024 tags");
}

#[test]
fn riding_is_the_commands_and_bounded() {
    let mut s = Scene::new("e-ride");
    let pig = s.summon("pig", [0.5, 60.0, 0.5]);
    let alex = offline_uuid("Alex");
    let ride = json!({"op": "entity.ride", "entity": alex, "vehicle": pig});
    assert_eq!(s.ok(ride.clone()), true);
    assert_eq!((&s.get(&alex)["vehicle"], &s.get(&pig)["passengers"]), (&json!(pig), &json!([alex])));
    s.no(ride.clone(), "\"vehicle\"");
    assert_eq!(s.ok(with(&ride, "vehicle", json!(null))), true);
    assert_eq!(s.ok(with(&ride, "vehicle", json!(null))), false);
    s.no(without(&ride, "vehicle"), "\"vehicle\"");
    s.no(with(&ride, "vehicle", json!(GONE)), "\"vehicle\"");
    s.no(json!({"op": "entity.ride", "entity": pig, "vehicle": alex}), "\"vehicle\"");
    s.no(json!({"op": "entity.ride", "entity": pig, "vehicle": pig}), "\"vehicle\"");
    // A tower as high as it goes, then one more, and not in a ring.
    let mut tower = vec![s.summon("zombie", [5.5, 60.0, 5.5])];
    while tower.len() < limits::RIDERS {
        let next = s.summon("zombie", [5.5, 60.0, 5.5]);
        s.ok(json!({"op": "entity.ride", "entity": next, "vehicle": tower.last()}));
        tower.push(next);
    }
    let next = s.summon("zombie", [5.5, 60.0, 5.5]);
    s.no(json!({"op": "entity.ride", "entity": next, "vehicle": tower.last()}), "\"vehicle\": no more than 16");
    s.no(json!({"op": "entity.ride", "entity": tower[0], "vehicle": tower[3]}), "\"vehicle\"");
}

// mob

#[test]
fn a_mob_takes_an_intent() {
    let mut s = Scene::new("m-intent");
    let zombie = s.summon("zombie", [0.5, 60.0, 0.5]);
    let pig = s.summon("pig", [9.5, 60.0, 0.5]);
    let ask = |what: Value| with(&what, "op", json!("mob.intent"));
    let intent = |what: Value| ask(with(&what, "entity", json!(zombie)));
    for good in [
        json!({"move_to": [5, 60, 5], "speed": 1.5, "within": 2}),
        json!({"move_to": pig}),
        json!({"look_at": offline_uuid("Alex")}),
        json!({"attack": pig, "speed": null}),
        json!({"stop": true}),
    ] {
        assert_eq!(s.ok(intent(good)), Value::Null);
    }
    let clear = json!({"op": "mob.clear_intent", "entity": zombie});
    assert_eq!((s.ok(clear.clone()), s.ok(clear)), (json!(true), json!(false)));
    for bad in [
        json!({}),
        json!({"move_to": [1, 2]}),
        json!({"move_to": [1e300, 2, 3]}),
        json!({"move_to": [5, 60, 5], "speed": 0}),
        json!({"move_to": [5, 60, 5], "speed": 1e9}),
        json!({"move_to": [5, 60, 5], "within": -1}),
        json!({"move_to": pig, "attack": pig}),
        json!({"attack": [1, 2, 3]}),
        json!({"dance": true}),
        json!({"stop": 1}),
    ] {
        s.no(intent(bad), "");
    }
    s.no(ask(json!({"stop": true, "entity": offline_uuid("Alex")})), "\"entity\": that isn't a mob");
    s.no(ask(json!({"stop": true, "entity": GONE})), "\"entity\"");
    let variant = json!({"op": "mob.variant", "entity": zombie, "variant": null});
    assert_eq!(s.ok(variant.clone()), Value::Null);
    s.no(without(&variant, "variant"), "\"variant\"");
    s.no(with(&variant, "variant", json!("no_mod:ghoul")), "\"variant\"");
    s.no(with(&variant, "variant", json!(5)), "\"variant\"");
    s.ok(json!({"op": "entity.hurt", "entity": zombie, "amount": 1e6}));
    s.no(intent(json!({"stop": true})), "\"entity\": that mob is dead");
}

/// Before events and `vc_init` have no game to work on.
#[test]
fn only_the_numbers_work_without_the_game() {
    let f = Folder::new("w-nogame");
    f.code("puppet", &puppet());
    let mods = f.start();
    assert_eq!(op(&mods, json!({"op": "world.state_id", "block": "stone"}), None), Ok(json!(Block::STONE.0)));
    let level = |id: &str| op(&mods, json!({"op": "world.level_number", "level": id}), None);
    for (n, id) in ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"].into_iter().enumerate() {
        assert_eq!(level(id), Ok(json!(n)));
    }
    let custom = "number_test:rooms/blue";
    let stem = json!({custom: {"type": "minecraft:overworld",
        "generator": crate::world::world_type::WorldKind::Debug.to_json()}});
    let levels = crate::world::custom_dimension::Registry::from_text(&stem.to_string()).unwrap();
    for d in [Dimension::Overworld, Dimension::Nether, Dimension::End, levels.custom()[0]] {
        assert_eq!(crate::mods::runtime::dimension(crate::mods::runtime::level_number(d)), Some(d));
    }
    for none in [-1, 9000, 70_000, i32::MAX] {
        assert_eq!(crate::mods::runtime::dimension(none), None);
    }
    assert!(level("no_mod:nowhere").unwrap_err().contains("\"level\""));
    for group in [&crate::mods::ops::world::GROUP, &crate::mods::ops::entity::GROUP, &crate::mods::ops::mob::GROUP] {
        for o in group.ops.iter().filter(|o| !["state_id", "level_number"].contains(&o.name)) {
            let error = op(&mods, json!({"op": format!("{}.{}", group.name, o.name)}), None).unwrap_err();
            assert!(error.contains("before event"), "{}.{}: {error}", group.name, o.name);
        }
    }
}

/// The SDK's types are made from the reference in `docs/mods.md`: each
/// operation is there, and its example is JSON with arguments the text names.
#[test]
fn every_operation_is_in_the_reference_with_an_example() {
    let text = include_str!("../../../docs/mods.md");
    for group in [&crate::mods::ops::world::GROUP, &crate::mods::ops::entity::GROUP, &crate::mods::ops::mob::GROUP] {
        for o in group.ops {
            let name = format!("{}.{}", group.name, o.name);
            let (_, part) = text.split_once(&format!("**`{name}`**")).unwrap_or_else(|| panic!("{name} isn't there"));
            let part = part.split("\n**`").next().unwrap();
            let example = part.split("```json\n").nth(1).and_then(|e| e.split("\n```").next()).unwrap_or_default();
            let lines: Vec<Value> = example.lines().map(|l| serde_json::from_str(l).expect(&name)).collect();
            assert!(!lines.is_empty() && lines.len().is_multiple_of(2), "{name}: a request and a reply");
            for pair in lines.chunks(2) {
                assert_eq!(pair[0]["op"], name);
                assert!(pair[1].get("ok").is_some(), "{name}");
                for key in pair[0].as_object().unwrap().keys().filter(|k| *k != "op") {
                    assert!(part.contains(&format!("`{key}`")), "{name}: {key}");
                }
            }
        }
    }
}

/// Prints what the dearest operations take and what they are charged, for
/// the numbers in `limits.rs`:
/// `cargo test --release --lib -- --ignored --nocapture what_operations_cost`.
#[test]
#[ignore = "it measures"]
fn what_operations_cost() {
    let mut s = Scene::new("measure");
    let show = |s: &mut Scene, what: &str, times: u32, request: &mut dyn FnMut(u32) -> Value| {
        let (mut took, mut fuel) = (Vec::new(), 0);
        for i in 0..times {
            let request = request(i);
            // The game's own part of each call, without a request's work.
            let start = std::time::Instant::now();
            let answer = s.op(request);
            took.push(start.elapsed().as_secs_f64() * 1e3);
            if let Err(e) = &answer {
                println!("{what}: {e}");
            }
            fuel = limits::TICK_FUEL - s.mods.0.as_ref().unwrap().running().unwrap().slots[0].fuel;
        }
        took.sort_by(f64::total_cmp);
        let middle = took[took.len() / 2];
        println!("{what:<44} {middle:>9.4} ms {fuel:>10} fuel {:>7.3} ms a million", middle / fuel as f64 * 1e6);
    };
    let at = |op: &str, pos: [i32; 3]| json!({"op": op, "level": HERE, "pos": pos});
    show(&mut s, "nothing (world.is_loaded)", 200, &mut |_| at("world.is_loaded", [0, 60, 0]));
    show(&mut s, "world.block", 200, &mut |_| at("world.block", [0, 59, 0]));
    // On and off again, so each changes something.
    let set = |s: &mut Scene, what: &str, pos: [i32; 3], block: &str| {
        show(s, &format!("world.set_block, {what}"), 101, &mut |i| {
            with(&at("world.set_block", pos), "block", json!([block, "air"][i as usize % 2]))
        });
    };
    set(&mut s, "stone on the ground", [5, 60, 5], "stone");
    set(&mut s, "stone high up", [5, 100, 5], "stone");
    set(&mut s, "glass", [5, 60, 5], "glass");
    set(&mut s, "a lamp in the open", [5, 80, 5], "glowstone");
    set(&mut s, "a lamp in the ground", [5, 40, 5], "glowstone");
    set(&mut s, "a torch on the ground", [5, 60, 5], "torch");
    // A roof of 32 by 32 with one hole.
    s.ok(json!({"op": "world.fill", "level": HERE, "from": [0, 75, 0], "to": [31, 75, 31], "block": "stone"}));
    set(&mut s, "a hole in a roof", [16, 75, 16], "stone");
    show(&mut s, "world.state_id", 100, &mut |_| json!({"op": "world.state_id", "block": "oak_stairs[half=top]"}));
    show(&mut s, "world.set_block, nothing changes", 100, &mut |_| {
        with(&at("world.set_block", [5, 60, 5]), "block", json!("air"))
    });
    let levels = limits::FILL_BLOCKS as i32 / 1024;
    let fill = |block: &str, mode: &str| {
        json!({"op": "world.fill", "level": HERE, "from": [0, 100, 0], "to": [31, 99 + levels, 31],
            "block": block, "mode": mode})
    };
    for (what, blocks, mode) in [
        ("stone and dirt", ["stone", "dirt"], "replace"),
        ("stairs", ["oak_stairs", "stone_stairs[half=top]"], "replace"),
        ("lamps and air", ["glowstone", "air"], "replace"),
        ("water and air", ["water", "air"], "replace"),
        ("chests and air", ["chest", "air"], "replace"),
        ("stone and air", ["stone", "air"], "replace"),
        ("strict", ["stone", "dirt"], "strict"),
        ("nothing changes", ["dirt", "dirt"], "replace"),
    ] {
        // What its light takes at the next tick is besides.
        let (mut light, mut cells) = (Vec::new(), 0);
        show(&mut s, &format!("world.fill, the most, {what}"), 7, &mut |i| fill(blocks[i as usize % 2], mode));
        for i in 0..6 {
            s.world().settle_light();
            s.ok(fill(blocks[i % 2], mode));
            let (start, before) = (std::time::Instant::now(), s.world().light_visits());
            s.world().settle_light();
            light.push(start.elapsed().as_secs_f64() * 1e3);
            cells = cells.max(s.world().light_visits() - before);
        }
        light.sort_by(f64::total_cmp);
        println!("    then its light: {:.3} to {:.3} ms, at most {cells} cells", light[0], light[5]);
    }
    show(&mut s, "world.fill, the most, filtered", 8, &mut |i| {
        with(&fill(["coarse_dirt", "dirt"][i as usize % 2], "replace"), "filter", json!("#minecraft:dirt"))
    });
    s.ok(fill("stone", "replace"));
    for thick in [1, limits::DESTROY_BLOCKS as i32 / 1024] {
        for mode in ["replace", "destroy"] {
            show(&mut s, &format!("world.fill, {} blocks, {mode}", thick * 1024), 5, &mut |i| {
                let to = json!([31, 99 + thick, 31]);
                with(&fill(["andesite", "diorite"][i as usize % 2], mode), "to", to)
            });
            s.world().drops.clear();
        }
    }
    show(&mut s, "world.set_block, destroy", 32, &mut |i| {
        with(&with(&at("world.set_block", [i as i32, 107, 0]), "block", json!("air")), "mode", json!("destroy"))
    });
    s.world().drops.clear();
    show(
        &mut s,
        "world.find_blocks, the most, none there",
        20,
        &mut |_| json!({"op": "world.find_blocks", "level": HERE, "from": [-32, 0, -32], "to": [31, 63, 31], "block": "gold_ore"}),
    );
    show(&mut s, "world.find_blocks, the most, 64 tags", 20, &mut |_| {
        json!({"op": "world.find_blocks", "level": HERE, "from": [-32, 0, -32], "to": [31, 63, 31],
            "block": vec!["#minecraft:logs"; 64], "limit": 4096})
    });
    // Far more different states than anyone builds with, and none of the kinds.
    let known = |b: &Block| crate::commands::blocks::state_java_id(*b).is_some_and(|id| !id.contains("coral"));
    let mut states = (1..STATE_CAPACITY as u16).map(Block).filter(known).take(2_000).cycle();
    for p in (0..30_000).map(|i| IVec3::new(i % 32, 200 + i / 1024, i / 32 % 32)) {
        s.world().place_by_command(p, states.next().unwrap(), true);
    }
    show(&mut s, "world.find_blocks, many states, 64 tags", 10, &mut |_| {
        json!({"op": "world.find_blocks", "level": HERE, "from": [0, 200, 0], "to": [31, 229, 31],
            "block": vec!["#minecraft:coral_blocks"; 64]})
    });
    // The dearest test: a block with many states and a property half of them don't have.
    let properties = crate::commands::blocks::properties;
    let mut kinds = std::collections::BTreeMap::<&str, Vec<Block>>::new();
    for b in (1..STATE_CAPACITY as u16).map(Block).filter(|b| !properties(*b).is_empty()) {
        if let Some(id) = crate::commands::blocks::state_java_id(b) {
            kinds.entry(id).or_default().push(b);
        }
    }
    let (id, all) = kinds.into_iter().max_by_key(|(_, all)| all.len()).unwrap();
    let (key, value) = properties(all[0]).pop().unwrap();
    println!("{} states of {id}, searched for {key}={value}", all.len());
    for (i, &b) in all.iter().cycle().take(30_000).enumerate() {
        let i = i as i32;
        s.world().place_by_command(IVec3::new(i % 32, 200 + i / 1024, i / 32 % 32), b, true);
    }
    show(&mut s, "world.find_blocks, 64 tests of a property", 10, &mut |_| {
        json!({"op": "world.find_blocks", "level": HERE, "from": [0, 200, 0], "to": [31, 229, 31],
            "block": vec![format!("{id}[{key}={value}]"); 64], "limit": 1})
    });
    // v1.13 Track 14: a box of blocks that those beside them decide about.
    for test in ["oak_fence[north=false]", "cobblestone_wall[north=none]", "redstone_wire[north=none]"] {
        let block = test.split('[').next().unwrap();
        let mut there = json!({"op": "world.fill", "level": HERE, "from": [0, 200, 0], "to": [31, 207, 31]});
        there = with(&with(&there, "block", json!(block)), "mode", json!("strict"));
        s.ok(there.clone());
        show(&mut s, &format!("world.find_blocks, {test}, twice"), 10, &mut |_| {
            json!({"op": "world.find_blocks", "level": HERE, "from": [0, 200, 0], "to": [31, 207, 31],
                "block": [test, test], "limit": 4096})
        });
        show(&mut s, &format!("world.fill, filtered by {test}"), 3, &mut |_| with(&there, "filter", json!(test)));
    }
    s.ok(json!({"op": "world.set_block", "level": HERE, "pos": [0, 200, 0], "block": "air"}));
    show(&mut s, "world.biome", 200, &mut |i| at("world.biome", [i as i32 % 60, 60, i as i32 / 60]));
    show(&mut s, "world.light", 200, &mut |i| at("world.light", [i as i32 % 60, 61, 0]));
    show(
        &mut s,
        "world.height",
        200,
        &mut |i| json!({"op": "world.height", "level": HERE, "x": i % 60, "z": 40, "map": "ocean_floor"}),
    );
    let ray = |to: [i32; 3]| json!({"op": "world.raycast", "level": HERE, "from": [-31.5, 61.5, -31.5], "direction": to, "distance": 256});
    show(&mut s, "world.raycast, 256 up", 100, &mut |_| ray([0, 1, 0]));
    show(&mut s, "world.raycast, 130 across, fluids", 100, &mut |_| {
        with(&with(&ray([1, 0, 1]), "fluids", json!(true)), "distance", json!(130))
    });
    // Past the open half of a row of slabs.
    for x in -31..=60 {
        s.put([x, 61, 50], "stone_slab[type=top]");
    }
    show(
        &mut s,
        "world.raycast, 90 under slabs",
        100,
        &mut |_| json!({"op": "world.raycast", "level": HERE, "from": [-31.5, 61.25, 50.5], "direction": [1, 0, 0], "distance": 90}),
    );
    let summon = |kind: &str| json!({"op": "entity.summon", "level": HERE, "pos": [0.5, 61, 0.5], "type": kind});
    for kind in ["pig", "zombie", "wolf", "horse", "villager", "ghast"] {
        show(&mut s, &format!("entity.summon, a {kind}"), 100, &mut |_| summon(kind));
    }
    let armed = json!({"equipment": {"head": {"id": "diamond_helmet", "count": 1}}, "Health": 5.0});
    show(&mut s, "entity.summon, with data", 100, &mut |_| with(&summon("zombie"), "data", armed.clone()));
    show(&mut s, "world.drop_item", 100, &mut |_| with(&at("world.drop_item", [0, 61, 0]), "item", json!("stone")));

    let stack = |slot: usize| {
        json!({"slot": slot, "item": {"id": "minecraft:diamond_sword", "count": 1, "components": {
        "minecraft:damage": slot, "minecraft:enchantments": {"minecraft:sharpness": 3, "minecraft:unbreaking": 2},
        "minecraft:custom_name": format!("Sword {slot}"), "minecraft:lore": ["One line", "and another"]}}})
    };
    let inner: Vec<Value> = (0..27).map(stack).collect();
    let boxes: Vec<Value> = (0..20)
        .map(|slot| {
            json!({"Slot": slot, "id": "minecraft:shulker_box", "count": 1,
            "components": {"minecraft:container": inner}})
        })
        .collect();
    s.put([5, 60, 5], "chest");
    let read = at("world.block_data", [5, 60, 5]);
    show(&mut s, "world.set_block_data, 540 swords", 1, &mut |_| {
        with(&at("world.set_block_data", [5, 60, 5]), "data", json!({"Items": boxes}))
    });
    show(&mut s, "world.block_data, 540 swords", 10, &mut |_| read.clone());
    show(&mut s, "world.block_data, 540 swords, SNBT", 10, &mut |_| with(&read, "as", json!("snbt")));
    let (json_form, snbt) = (s.ok(read.clone()), s.ok(with(&read, "as", json!("snbt"))));
    println!("  {} bytes of JSON, {} of SNBT", json_form.to_string().len(), snbt.as_str().unwrap().len());
    for (name, v) in [("JSON", json_form), ("SNBT", snbt)] {
        show(&mut s, &format!("world.set_block_data, the same {name}"), 10, &mut |_| {
            with(&at("world.set_block_data", [5, 60, 5]), "data", v.clone())
        });
    }

    let mob = s.summon("zombie", [9.5, 61.0, 9.5]);
    let on = |op: &str| json!({"op": op, "entity": mob});
    show(&mut s, "entity.data", 100, &mut |_| on("entity.data"));
    show(&mut s, "entity.merge_data", 100, &mut |i| with(&on("entity.merge_data"), "data", json!({"Air": i})));
    show(&mut s, "entity.effect", 100, &mut |i| {
        with(&with(&on("entity.effect"), "effect", json!("speed")), "ticks", json!(100 + i))
    });
    show(&mut s, "entity.set_attribute", 64, &mut |i| {
        let add = json!({"id": format!("a:b{i}"), "amount": 1, "operation": "add_value"});
        with(&with(&on("entity.set_attribute"), "attribute", json!("max_health")), "add", add)
    });
    show(&mut s, "entity.hurt", 20, &mut |_| with(&on("entity.hurt"), "amount", json!(0.01)));
    show(&mut s, "mob.intent", 100, &mut |_| with(&on("mob.intent"), "move_to", json!([5, 60, 5])));
    show(&mut s, "entity.tag, with up to 1,024", 1023, &mut |i| {
        with(&on("entity.tag"), "tag", json!(format!("tag-number-{i}")))
    });
    show(&mut s, "entity.untag, of 1,023", 100, &mut |i| {
        with(&on("entity.untag"), "tag", json!(format!("tag-number-{i}")))
    });
    let long: Vec<String> = (0..400).map(|i| format!("{i:0>256}")).collect();
    s.ok(with(&on("entity.merge_data"), "data", json!({"Tags": long})));
    show(&mut s, "entity.tag, with 400 of 256 characters", 50, &mut |i| {
        with(&on("entity.tag"), "tag", json!(format!("{i:x>256}")))
    });
    let tags: Vec<String> = (0..1024).map(|i| format!("other-{i}")).collect();
    show(&mut s, "entity.merge_data, 1,024 tags", 3, &mut |i| {
        with(&on("entity.merge_data"), "data", json!({"Tags": tags, "Air": i}))
    });

    let entities = s.entities();
    while entities.mobs.len() < limits::ENTITIES - 200 {
        let i = entities.mobs.len() as f64;
        entities.spawn(crate::entity::MobKind::Bat, DVec3::new(i % 60.0, 100.0 + i / 100.0, 30.0));
    }
    let last = s.summon("zombie", [20.5, 61.0, 20.5]);
    println!("with {} mobs in the level", s.entities().mobs.len());
    show(&mut s, "entity.get", 50, &mut |_| json!({"op": "entity.get", "entity": last}));
    show(&mut s, "entity.velocity", 50, &mut |_| json!({"op": "entity.velocity", "entity": last}));
    let find = json!({"op": "entity.find", "level": HERE, "center": [0, 60, 0], "limit": 1});
    show(&mut s, "entity.find, one", 20, &mut |_| find.clone());
    show(&mut s, "entity.find, one of 64 tags", 20, &mut |_| with(&find, "type", json!(vec!["#minecraft:undead"; 64])));
    show(&mut s, "entity.find, one of a type", 20, &mut |_| with(&find, "type", json!("minecraft:zombie")));
    show(&mut s, "entity.find, 64", 20, &mut |_| with(&find, "limit", json!(64)));
    show(&mut s, "entity.find, 512", 5, &mut |_| with(&find, "limit", json!(512)));
    show(&mut s, "world.raycast at entities", 20, &mut |_| with(&ray([0, 1, 0]), "entities", json!(true)));
    let ids: Vec<Value> = {
        let found = s.ok(with(&with(&find, "limit", json!(20)), "type", json!("bat")));
        found.as_array().unwrap().iter().map(|e| e["uuid"].clone()).collect()
    };
    show(&mut s, "entity.remove", 20, &mut |i| json!({"op": "entity.remove", "entity": ids[i as usize]}));

    // The library's part of a blast; the players' and the sound are little.
    println!("blasts of the world and its entities, without the request:");
    let middle = |mut took: Vec<f64>| {
        took.sort_by(f64::total_cmp);
        took[took.len() / 2]
    };
    let center = DVec3::new(16.5, 122.5, 16.5);
    for (name, power) in ["stone", "dirt", "oak_leaves", "slime_block"]
        .into_iter()
        .flat_map(|b| [4.0_f32, 8.0, limits::EXPLOSION_POWER as f32].map(|power| (b, power)))
    {
        let reach = power as i32 + 6;
        let block = crate::mods::values::read_block(&json!(name)).unwrap();
        let (mut took, mut broke) = (Vec::new(), 0);
        for _ in 0..5 {
            let world = s.world();
            let c = center.floor().as_ivec3();
            for x in -reach..=reach {
                for (y, z) in (-reach..=reach).flat_map(|y| (-reach..=reach).map(move |z| (y, z))) {
                    world.place_by_command(c + IVec3::new(x, y, z), block, true);
                }
            }
            let start = std::time::Instant::now();
            let cells = world.exploded_cells(center, power);
            broke = world.detonate_with_bee_release(&cells, power, true, true, false, false);
            took.push(start.elapsed().as_secs_f64() * 1e3);
            world.drops.clear();
        }
        let took = middle(took);
        let unit = took / f64::from(power * power) * 2e6;
        println!("{name}, power {power}: {took:.3} ms, {broke} broke; {unit:.0} fuel by its power squared");
    }
    for kind in [crate::entity::MobKind::Zombie, crate::entity::MobKind::Ghast] {
        let (_, world, entities) = &mut s.levels[1];
        for i in 0..100 {
            entities.spawn(kind, DVec3::new(f64::from(i % 10) * 0.5, 80.0, 12.0 + f64::from(i / 10) * 0.5));
        }
        let start = std::time::Instant::now();
        entities.explode_by(world, DVec3::new(2.0, 80.0, 0.0), 8.0, (false, false), None);
        let took = start.elapsed().as_secs_f64() * 1e3;
        let lines: f64 = entities
            .mobs
            .iter()
            .map(|m| (m.pos.distance(DVec3::new(2.0, 80.0, 0.0)), m.aabb()))
            .filter(|(d, _)| *d <= 16.0)
            .map(|(d, (min, max))| (2.0 * (max - min) + 2.0).element_product() * d)
            .sum();
        println!("100 of {kind:?}: {took:.3} ms, {:.1} fuel for each block of line", took * 2e6 / lines);
        entities.mobs.clear();
    }
}

/// `i32::abs` wraps for the lowest number, so the bounds don't use it.
#[test]
fn a_spawn_point_at_the_lowest_whole_number_is_outside_the_world() {
    let mut s = Scene::new("review-spawn");
    let alex = offline_uuid("Alex");
    let at = |x: i32, z: i32| json!({"op": "player.spawn_point", "player": alex, "pos": [x, 64, z]});
    s.no(at(30_000_001, 0), "outside the world");
    s.no(at(i32::MIN + 1, 0), "outside the world");
    s.no(at(i32::MIN, 0), "outside the world");
    s.no(at(0, i32::MIN), "outside the world");
}

mod review;

/// v1.14: a mod that takes a block away and puts back what it read. A hedge
/// or a roof has no log in reach, and stays only while its leaves aren't
/// taken for cut-off ones.
#[test]
fn a_leaf_put_back_as_it_was_read_stays() {
    let mut s = Scene::new("w-leaf");
    let (pos, p) = ([1, 60, 1], IVec3::new(1, 60, 1));
    let natural = Block(7);
    for mode in ["replace", "strict"] {
        s.world().set_block(p, natural);
        let read = s.ok(json!({"op": "world.block", "level": HERE, "pos": pos}));
        assert_eq!(read["properties"]["persistent"], "false");
        assert_eq!(s.ok(json!({"op": "world.state_id", "block": read})), 7);
        s.put(pos, "air");
        s.ok(json!({"op": "world.set_block", "level": HERE, "pos": pos, "block": read, "mode": mode}));
        assert_eq!(s.world().get_block(p), Some(natural), "{mode}: {read}");
        // It is still found by what was read of it.
        let find = json!({"op": "world.find_blocks", "level": HERE, "from": pos, "to": pos, "block": read});
        assert_eq!(s.ok(find), json!([pos]), "{mode}");
    }
}
