//! The operations of `world`, `entity`, `mob`, `command`, `score` and
//! `effect` against the fake game: the requests they make, compared with the
//! examples of `docs/mods.md`, and what they make of the replies there.

use std::fmt::Debug;

use voxelcraft_mod::command::{
    self, Caller, Permission, Reply, block, block_pos, boolean, choice, entities, greedy, int, item, literal, number,
    player, players, pos, text, word,
};
use voxelcraft_mod::effect::{self, Category};
use voxelcraft_mod::entity::{self, Operation};
use voxelcraft_mod::mob;
use voxelcraft_mod::score::{self, Look, Slot};
use voxelcraft_mod::testing::Game;
use voxelcraft_mod::text::Text;
use voxelcraft_mod::world::{self, HeightMap, Hit};
use voxelcraft_mod::{
    Block, BlockPos, Face, Handlers, Item, Level, Result, Rotation, State, Uuid, Value, Vec3, info, json,
};

const LEVEL: Level = Level::Overworld;
const HERE: BlockPos = BlockPos::new(10, 64, -3);
/// The entities of the examples in `docs/mods.md`.
const PIG: &str = "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11";
const BOB: &str = "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10";

fn id(text: &str) -> Uuid {
    text.parse().unwrap()
}

/// Every example of `docs/mods.md`: a request, and the reply after it.
fn examples() -> Vec<(Value, Value)> {
    let text = include_str!("../../../docs/mods.md");
    let blocks = text.split("```json\n").skip(1).map(|b| b.split("```").next().unwrap());
    let values: Vec<Value> =
        blocks.flat_map(|b| serde_json::Deserializer::from_str(b).into_iter().map_while(|v| v.ok())).collect();
    values.windows(2).filter(|w| w[0]["op"].is_string()).map(|w| (w[0].clone(), w[1]["ok"].clone())).collect()
}

/// A number as JSON has it: the reference writes 4 where the crate has 4.0.
fn plain(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(a) => a.iter().map(plain).collect(),
        // An argument that is null is one left out.
        Value::Object(o) => o.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), plain(v))).collect(),
        other => other.clone(),
    }
}

fn nothing(_: &mut Handlers) -> Result {
    Ok(())
}

/// The fake game, which gives every operation the reply that is set.
struct Fake {
    game: Game,
}

impl Fake {
    fn new() -> Fake {
        let mut game = Game::server(nothing);
        game.take_calls();
        Fake { game }
    }

    /// Runs `f`, which makes the request `wanted` and is told `reply`.
    fn asks<T>(&mut self, wanted: Value, reply: Value, f: impl FnOnce() -> Result<T>) -> T {
        let op = wanted["op"].as_str().unwrap();
        self.game.reply(op, move |_| Ok(reply.clone()));
        let out = f().unwrap_or_else(|e| panic!("{wanted}: {e}"));
        let calls = self.game.take_calls();
        assert_eq!(calls.iter().map(plain).collect::<Vec<_>>(), [plain(&wanted)]);
        out
    }

    /// [`Fake::asks`] with the `n`th example of `op` in the reference.
    fn example<T>(&mut self, op: &str, n: usize, f: impl FnOnce() -> Result<T>) -> T {
        let found = examples().into_iter().filter(|(request, _)| request["op"] == op).nth(n);
        let (request, reply) = found.unwrap_or_else(|| panic!("docs/mods.md has no example {n} of {op}"));
        self.asks(request, reply, f)
    }
}

fn same<T: PartialEq + Debug>(a: T, b: T) {
    assert_eq!(a, b);
}

/// The reference's table of operations against the files of these groups.
#[test]
fn every_operation_of_these_groups_has_a_function() {
    let files = [
        ("world", include_str!("../src/world.rs")),
        ("entity", include_str!("../src/entity.rs")),
        ("mob", include_str!("../src/mob.rs")),
        ("command", include_str!("../src/command.rs")),
        ("score", include_str!("../src/score.rs")),
        ("effect", include_str!("../src/effect.rs")),
    ];
    let mut found = 0;
    for (group, code) in files {
        let start = format!("| `{group}` | ");
        let (_, operations) = include_str!("../../../docs/mods.md").split_once("\n## Operations\n").unwrap();
        let row = operations.lines().find_map(|l| l.strip_prefix(&start));
        for op in row.unwrap().split('`').skip(1).step_by(2) {
            assert!(code.contains(&format!("\"{group}.{op}\"")), "{group}.{op}");
            found += 1;
        }
    }
    assert_eq!(found, 14 + 17 + 3 + 2 + 5 + 3);
}

#[test]
fn world_reads_and_changes_blocks() {
    let mut g = Fake::new();
    same(g.example("world.block", 0, || world::block(LEVEL, HERE)), "minecraft:oak_log[axis=y]".into());
    let chest = "minecraft:chest[facing=east]";
    // A block goes out as an object, which is the same block.
    let object = |b: &str| json!(Block::from(b));
    let apples = json!({"Items": [{"Slot": 0, "id": "minecraft:apple", "count": 3}]});
    let set = |more: Value| {
        let mut out = json!({"op": "world.set_block", "level": LEVEL, "pos": HERE, "block": object(chest)});
        out.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        out
    };
    let changed =
        g.asks(set(json!({"data": apples})), json!(true), || world::set_block(LEVEL, HERE, chest).data(apples).run());
    assert!(changed);
    for (mode, request) in [
        ("destroy", world::set_block(LEVEL, HERE, chest).destroy()),
        ("keep", world::set_block(LEVEL, HERE, chest).keep()),
        ("strict", world::set_block(LEVEL, HERE, chest).strict()),
    ] {
        assert!(!g.asks(set(json!({"mode": mode})), json!(false), || request.run()));
    }
    let snbt = "{Items:[]}";
    g.asks(set(json!({"data": snbt})), json!(true), || world::set_block(LEVEL, HERE, chest).data(snbt).run());

    let (a, b) = (BlockPos::new(0, 64, 0), BlockPos::new(9, 67, 9));
    let fill = |more: Value| {
        let glass = json!({"id": "minecraft:glass"});
        let mut out = json!({"op": "world.fill", "level": LEVEL, "from": a, "to": b, "block": glass});
        out.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        out
    };
    let glass = || world::fill(LEVEL, a, b, "minecraft:glass");
    for (mode, request) in [
        ("outline", glass().outline()),
        ("hollow", glass().hollow()),
        ("destroy", glass().destroy()),
        ("keep", glass().keep()),
        ("strict", glass().strict()),
    ] {
        same(g.asks(fill(json!({"mode": mode})), json!(272), || request.run()), 272);
    }
    let logs = json!({"id": "#minecraft:logs", "properties": {"axis": "y"}});
    g.asks(fill(json!({"filter": logs})), json!(0), || glass().only("#minecraft:logs[axis=y]").run());

    let stone = json!({"op": "world.state_id", "block": {"id": "minecraft:stone"}});
    same(g.asks(stone, json!(1), || world::state_id("minecraft:stone")), State(1));
    let data = g.example("world.block_data", 0, || world::block_data(LEVEL, HERE)).unwrap();
    same(&data["Items"][0]["id"], &json!("minecraft:apple"));
    let read = json!({"op": "world.block_data", "level": LEVEL, "pos": HERE});
    same(g.asks(read, json!(null), || world::block_data(LEVEL, HERE)), None);
    let read = json!({"op": "world.block_data", "level": LEVEL, "pos": HERE, "as": "snbt"});
    same(g.asks(read, json!("{x:10}"), || world::block_snbt(LEVEL, HERE)), Some("{x:10}".into()));
    let named = json!({"CustomName": "Loot"});
    assert!(g.example("world.set_block_data", 0, || world::set_block_data(LEVEL, HERE, named)));
}

#[test]
fn world_tells_of_places() {
    let mut g = Fake::new();
    same(g.example("world.biome", 0, || world::biome(LEVEL, HERE)), "minecraft:plains".into());
    let light = g.example("world.light", 0, || world::light(LEVEL, HERE.up(1)));
    same((light.block, light.sky, light.now), (0, Some(15), Some(4)));
    let dark = json!({"block": 7, "sky": null, "now": null});
    let light = g.asks(json!({"op": "world.light", "level": LEVEL, "pos": HERE}), dark, || world::light(LEVEL, HERE));
    same((light.block, light.sky, light.now), (7, None, None));
    same(g.example("world.height", 0, || world::height(LEVEL, 10, -3, None)), 64);
    for (name, map) in [
        ("motion_blocking", HeightMap::MotionBlocking),
        ("motion_blocking_no_leaves", HeightMap::MotionBlockingNoLeaves),
        ("ocean_floor", HeightMap::OceanFloor),
        ("world_surface", HeightMap::WorldSurface),
    ] {
        let wanted = json!({"op": "world.height", "level": LEVEL, "x": 10, "z": -3, "map": name});
        same(g.asks(wanted, json!(-64), || world::height(LEVEL, 10, -3, map)), -64);
    }
    assert!(!g.example("world.is_loaded", 0, || world::is_loaded(Level::Nether, BlockPos::new(0, 64, 0))));

    let (eyes, east) = (Vec3::new(0.5, 65.5, 0.5), Vec3::new(1.0, 0.0, 0.0));
    let Some(Hit::Block(hit)) = g.example("world.raycast", 0, || world::raycast(LEVEL, eyes, east).run()) else {
        panic!("a block")
    };
    same((hit.pos, hit.face, hit.distance), (BlockPos::new(10, 65, 0), Some(Face::West), 9.5));
    same((hit.block, hit.point), ("minecraft:stone".into(), Vec3::new(10.0, 65.5, 0.5)));
    let hit = g.example("world.raycast", 1, || world::raycast(LEVEL, eyes, east).entities().run()).unwrap();
    same(hit.point(), Vec3::new(4.05, 65.5, 0.5));
    let Hit::Entity(hit) = hit else { panic!("an entity") };
    same((hit.entity, hit.kind.as_str(), hit.distance), (id(PIG), "minecraft:pig", 3.55));
    let wanted = json!({
        "op": "world.raycast", "level": LEVEL, "from": eyes, "direction": east, "distance": 8, "fluids": true,
        "entities": true, "ignore": [PIG]
    });
    let look = || world::raycast(LEVEL, eyes, east).distance(8.0).fluids().entities().ignore([id(PIG)]).run();
    same(g.asks(wanted.clone(), json!(null), look), None);
    // The line began inside the block.
    let inside = json!({
        "hit": "block", "pos": [0, 65, 0], "block": {"id": "minecraft:water"}, "face": null,
        "point": eyes, "distance": 0.0
    });
    let Some(Hit::Block(hit)) = g.asks(wanted, inside, look) else { panic!("a block") };
    same(hit.face, None);
}

#[test]
fn world_makes_blasts_items_and_searches() {
    let mut g = Fake::new();
    let middle = Vec3::new(0.5, 64.0, 0.5);
    g.example("world.explode", 0, || world::explode(LEVEL, middle, 4.0).by(id(PIG)).run());
    let wanted = json!({
        "op": "world.explode", "level": LEVEL, "pos": middle, "power": 3, "fire": true, "break_blocks": false
    });
    g.asks(wanted, json!(null), || world::explode(LEVEL, middle, 3.0).fire().keep_blocks().run());

    let at = middle + Vec3::new(0.0, 1.0, 0.0);
    let gems = Item::new("minecraft:diamond").count(3);
    same(g.example("world.drop_item", 0, || world::drop_item(LEVEL, at, gems).run()), id(BOB));
    let wanted = json!({
        "op": "world.drop_item", "level": LEVEL, "pos": at, "item": {"id": "minecraft:bread", "count": 1},
        "velocity": [0, 0.5, 0], "pickup_delay": 20
    });
    let drop = world::drop_item(LEVEL, at, "minecraft:bread").velocity(Vec3::new(0.0, 0.5, 0.0)).pickup_delay(20);
    g.asks(wanted, json!(BOB), || drop.run());

    let (a, b) = (BlockPos::new(-16, 0, -16), BlockPos::new(15, 63, 15));
    let wanted = json!({
        "op": "world.find_blocks", "level": LEVEL, "from": a, "to": b,
        "block": [{"id": "minecraft:diamond_ore"}, {"id": "#minecraft:logs"}]
    });
    let ores = ["minecraft:diamond_ore", "#minecraft:logs"];
    let found = g.asks(wanted, json!([[3, 12, -9], [4, 12, -9]]), || world::find_blocks(LEVEL, a, b, ores, None));
    same(found, vec![BlockPos::new(3, 12, -9), BlockPos::new(4, 12, -9)]);
    let wanted = json!({
        "op": "world.find_blocks", "level": LEVEL, "from": a, "to": b, "block": [{"id": "minecraft:stone"}], "limit": 5
    });
    g.asks(wanted, json!([]), || world::find_blocks(LEVEL, a, b, [Block::new("minecraft:stone")], 5));
}

#[test]
fn entities_are_found_and_told_of() {
    let mut g = Fake::new();
    let wolf = g.example("entity.get", 0, || entity::get(id(PIG)));
    same((wolf.uuid, wolf.kind.as_str(), wolf.base.as_deref()), (id(PIG), "embers:ember_wolf", Some("minecraft:wolf")));
    same((wolf.name.as_str(), wolf.level, wolf.pos), ("Ember Wolf", LEVEL, Vec3::new(0.5, 64.0, 0.5)));
    same((wolf.rotation, wolf.velocity), (Rotation::new(90.0, 0.0), Some(Vec3::default())));
    same((wolf.health, wolf.max_health, wolf.on_ground), (Some(30.0), Some(30.0), Some(true)));
    same((wolf.tags, wolf.age, wolf.passengers, wolf.vehicle), (vec!["boss".into()], Some(0), vec![], None));
    // A painting has next to nothing, and rides nothing.
    let painting = json!({
        "uuid": BOB, "type": "minecraft:painting", "base": null, "name": "Painting", "level": "minecraft:the_end",
        "pos": [0, 64, 0], "rotation": [0, 0], "velocity": null, "health": null, "max_health": null, "on_ground": null,
        "tags": [], "age": null, "passengers": [PIG], "vehicle": PIG
    });
    let painting = g.asks(json!({"op": "entity.get", "entity": BOB}), painting, || entity::get(id(BOB)));
    same((painting.velocity, painting.health, painting.age, painting.on_ground), (None, None, None, None));
    same((painting.passengers, painting.vehicle), (vec![id(PIG)], Some(id(PIG))));

    let center = Vec3::new(0.0, 64.0, 0.0);
    let (_, reply) = examples().into_iter().find(|(r, _)| r["op"] == "entity.find").unwrap();
    let wanted = json!({
        "op": "entity.find", "level": LEVEL, "type": ["#minecraft:undead"], "center": center, "radius": 16, "limit": 1
    });
    let find = entity::find(LEVEL).kind("#minecraft:undead").near(center, 16.0).limit(1);
    let found = g.asks(wanted, reply, || find.run());
    same((found.len(), found[0].kind.as_str(), found[0].age), (1, "minecraft:zombie", None));
    let mut finds = |more: Value, find: entity::Find| {
        let mut wanted = json!({"op": "entity.find", "level": LEVEL});
        wanted.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        assert!(g.asks(wanted, json!([]), || find.run()).is_empty());
    };
    let any = || entity::find(LEVEL);
    finds(json!({}), any());
    let kinds = json!({"type": ["minecraft:cow", "minecraft:pig"], "tag": "herd"});
    finds(kinds, any().kind("minecraft:cow").tag("herd").kind("minecraft:pig"));
    finds(json!({"from": [0, 0, 0], "to": [1.5, 2, 3]}), any().within(Vec3::default(), Vec3::new(1.5, 2.0, 3.0)));
    finds(json!({"center": center, "sort": "nearest"}), any().nearest(center));
    finds(json!({"center": center, "sort": "furthest", "radius": 5}), any().near(center, 5.0).furthest(center));
}

#[test]
fn entities_come_go_and_move() {
    let mut g = Fake::new();
    let (at, pig, bob) = (Vec3::new(0.5, 64.0, 0.5), id(PIG), id(BOB));
    let data = json!({"CustomName": "Bob", "PersistenceRequired": true});
    let summon = entity::summon(LEVEL, at, "minecraft:zombie").data(data);
    same(g.example("entity.summon", 0, || summon.run()), bob);
    let wanted = json!({
        "op": "entity.summon", "level": LEVEL, "pos": at, "type": "embers:ghoul", "data": "{NoAI:1b}", "rotation": [90, 0]
    });
    let ghoul = entity::summon(LEVEL, at, "embers:ghoul").data("{NoAI:1b}").rotation(Rotation::new(90.0, 0.0));
    g.asks(wanted, json!(BOB), || ghoul.run());
    let wanted = json!({"op": "entity.summon", "level": LEVEL, "pos": at, "type": "minecraft:lightning_bolt"});
    g.asks(wanted, json!(null), || entity::lightning(LEVEL, at));
    for bolt in ["minecraft:lightning_bolt", "lightning_bolt"] {
        let error = entity::summon(LEVEL, at, bolt).run().unwrap_err();
        assert!(error.to_string().contains("entity::lightning"), "{error}");
        assert!(g.game.take_calls().is_empty(), "nothing struck");
    }
    g.example("entity.remove", 0, || entity::remove(bob));
    let far = entity::teleport(pig, Vec3::new(100.5, 70.0, 0.5));
    g.example("entity.teleport", 0, || far.clone().rotation(Rotation::new(180.0, 0.0)).run());
    let wanted = json!({"op": "entity.teleport", "entity": PIG, "pos": [100.5, 70, 0.5], "level": Level::End});
    g.asks(wanted, json!(null), || far.level(Level::End).run());

    let up = Vec3::new(0.0, 0.8, 0.0);
    same(g.example("entity.velocity", 0, || entity::add_velocity(pig, up)), up);
    let wanted = json!({"op": "entity.velocity", "entity": PIG});
    same(g.asks(wanted, json!([0, 0.8, 0]), || entity::velocity(pig)), up);
    let wanted = json!({"op": "entity.velocity", "entity": PIG, "velocity": up});
    same(g.asks(wanted, json!([0, 0.8, 0]), || entity::set_velocity(pig, up)), up);

    assert!(g.example("entity.ride", 0, || entity::ride(pig, bob)));
    // Here the null must be there.
    g.game.reply("entity.ride", |_| Ok(json!(false)));
    same(entity::dismount(pig), Ok(false));
    same(g.game.take_calls(), vec![json!({"op": "entity.ride", "entity": PIG, "vehicle": null})]);
    assert!(g.example("entity.tag", 0, || entity::tag(pig, "vip")));
    assert!(g.example("entity.untag", 0, || entity::untag(pig, "vip")));
}

#[test]
fn entities_are_hurt_healed_and_changed() {
    let mut g = Fake::new();
    let (pig, bob) = (id(PIG), id(BOB));
    assert!(g.example("entity.hurt", 0, || entity::hurt(bob, 6.0).kind("minecraft:magic").by(pig).run()));
    let wanted = json!({"op": "entity.hurt", "entity": BOB, "amount": 1.5});
    assert!(!g.asks(wanted, json!(false), || entity::hurt(bob, 1.5).run()));
    same(g.example("entity.heal", 0, || entity::heal(bob, 4.0)), 18.0);
    same(g.example("entity.data", 0, || entity::snbt(bob)), "{Health:20.0f,CustomName:\"Bob\"}".into());
    let wanted = json!({"op": "entity.data", "entity": BOB});
    same(g.asks(wanted, json!({"Health": 20.0}), || entity::data(bob))["Health"].as_f64(), Some(20.0));
    assert!(g.example("entity.merge_data", 0, || entity::merge_data(bob, json!({"NoAI": true}))));

    let speed = || entity::effect(pig, "minecraft:speed");
    assert!(g.example("entity.effect", 0, || speed().ticks(200).amplifier(1).run()));
    let wanted = json!({
        "op": "entity.effect", "entity": PIG, "effect": "minecraft:speed", "infinite": true, "particles": false
    });
    g.asks(wanted, json!(false), || speed().infinite().hide_particles().run());
    assert!(g.example("entity.clear_effect", 0, || entity::clear_effect(pig, None)));
    let wanted = json!({"op": "entity.clear_effect", "entity": PIG, "effect": "minecraft:speed"});
    g.asks(wanted, json!(false), || entity::clear_effect(pig, "minecraft:speed"));

    let health = "minecraft:max_health";
    let read = g.example("entity.attribute", 0, || entity::attribute(pig, health));
    same((read.value, read.base, read.default, read.modifiers.len()), (24.0, 20.0, 20.0, 1));
    let boost = &read.modifiers[0];
    same((boost.id.as_str(), boost.amount, boost.operation), ("my_mod:boost", 4.0, Operation::AddValue));
    let change = || entity::set_attribute(pig, health);
    let boosted = g.example("entity.set_attribute", 0, || change().add("my_mod:boost", 4.0, Operation::AddValue).run());
    same(&boosted, &read);
    let (_, reply) = examples().into_iter().find(|(r, _)| r["op"] == "entity.attribute").unwrap();
    for (name, operation) in
        [("add_multiplied_base", Operation::AddMultipliedBase), ("add_multiplied_total", Operation::AddMultipliedTotal)]
    {
        let wanted = json!({
            "op": "entity.set_attribute", "entity": PIG, "attribute": health, "base": 30, "remove": "a:b",
            "add": {"id": "a:c", "amount": 0.5, "operation": name}
        });
        g.asks(wanted, reply.clone(), || change().base(30.0).remove("a:b").add("a:c", 0.5, operation).run());
    }
    let wanted = json!({"op": "entity.set_attribute", "entity": PIG, "attribute": health, "reset": true});
    g.asks(wanted, reply, || change().reset().run());
}

#[test]
fn mobs_are_told_what_to_do() {
    let mut g = Fake::new();
    let (pig, bob) = (id(PIG), id(BOB));
    g.example("mob.intent", 0, || mob::move_to(bob, Vec3::new(10.0, 64.0, -3.0)).speed(1.2).run());
    let mut intends = |more: Value, f: &dyn Fn() -> Result| {
        let mut wanted = json!({"op": "mob.intent", "entity": BOB});
        wanted.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        g.asks(wanted, json!(null), f);
    };
    intends(json!({"move_to": PIG, "within": 3}), &|| mob::move_to(bob, pig).within(3.0).run());
    intends(json!({"move_to": [10.5, 64, -2.5]}), &|| mob::move_to(bob, HERE).run());
    intends(json!({"look_at": [1, 2, 3]}), &|| mob::look_at(bob, Vec3::new(1.0, 2.0, 3.0)));
    intends(json!({"look_at": PIG}), &|| mob::look_at(bob, pig));
    intends(json!({"attack": PIG}), &|| mob::attack(bob, pig, None));
    intends(json!({"attack": PIG, "speed": 1.5}), &|| mob::attack(bob, pig, 1.5));
    intends(json!({"stop": true}), &|| mob::stop(bob));
    assert!(g.example("mob.clear_intent", 0, || mob::clear_intent(bob)));
    g.example("mob.variant", 0, || mob::variant(bob, "embers:ghoul"));
    mob::clear_variant(bob).unwrap();
    same(g.game.take_calls(), vec![json!({"op": "mob.variant", "entity": BOB, "variant": null})]);
}

#[test]
fn scores_are_kept_and_shown() {
    let mut g = Fake::new();
    same(g.example("score.add", 0, || score::add("gems", "Alex", 5)), 12);
    let wanted = json!({"op": "score.get", "objective": "gems", "holder": PIG});
    same(g.asks(wanted.clone(), json!(-3), || score::get("gems", id(PIG))), Some(-3));
    same(g.asks(wanted, json!(null), || score::get("gems", id(PIG))), None);
    let wanted = json!({"op": "score.set", "objective": "gems", "holder": "#total", "value": 7});
    g.asks(wanted, json!(7), || score::set("gems", String::from("#total"), 7));
    let title = json!({"text": "Gems", "color": "green"});
    assert!(g.example("score.objective", 0, || score::create("gems").title(title).run()));
    let wanted = json!({
        "op": "score.objective", "action": "create", "name": "hp", "criterion": "health", "title": "Health"
    });
    assert!(!g.asks(wanted, json!(false), || score::create("hp").criterion("health").title("Health").run()));
    let list = g.example("score.objective", 1, score::objectives);
    same((list[0].name.as_str(), list[0].criterion.as_str(), list[0].display), ("gems", "dummy", Look::Integer));
    same(&json!(list[0].title)["extra"][0]["text"], &json!("Gems"));
    let hearts = json!([{"name": "hp", "criterion": "health", "title": "hp", "display": "hearts"}]);
    let list = g.asks(json!({"op": "score.objective", "action": "list"}), hearts, score::objectives);
    same((&list[0].title, list[0].display), (&Text::new("hp"), Look::Hearts));
    let wanted = json!({"op": "score.objective", "action": "remove", "name": "hp"});
    assert!(g.asks(wanted, json!(true), || score::remove("hp")));
    assert!(g.example("score.display", 0, || score::display(Slot::Sidebar, "gems")));
    for (name, slot) in [
        ("list", Slot::List),
        ("below_name", Slot::BelowName),
        ("sidebar.team.dark_red", Slot::TeamSidebar("dark_red".into())),
    ] {
        assert!(!g.asks(json!({"op": "score.display", "slot": name}), json!(false), || score::display(slot, None)));
    }
}

#[test]
fn sounds_and_particles_go_out() {
    let mut g = Fake::new();
    let (at, bell) = (Vec3::new(8.5, 61.0, 8.5), "minecraft:block.bell.use");
    same(g.example("effect.sound", 0, || effect::sound(bell).at(LEVEL, at).volume(2.0).run()), 3);
    let wanted = json!({
        "op": "effect.sound", "sound": bell, "entity": PIG, "players": [BOB], "category": "block", "pitch": 0.5,
        "min_volume": 0.25
    });
    let sound = effect::sound(bell).at_entity(id(PIG)).to([id(BOB)]).category(Category::Block);
    same(g.asks(wanted, json!(0), || sound.pitch(0.5).min_volume(0.25).run()), 0);
    let wanted = json!({"op": "effect.stop_sound", "sound": bell, "category": "music", "players": [PIG, BOB]});
    let stop = effect::stop_sound().sound(bell).category(Category::Music).to(vec![id(PIG), id(BOB)]);
    g.asks(wanted, json!(null), || stop.run());
    g.asks(json!({"op": "effect.stop_sound"}), json!(null), || effect::stop_sound().run());
    let categories = [
        (Category::Master, "master"),
        (Category::Record, "record"),
        (Category::Weather, "weather"),
        (Category::Hostile, "hostile"),
        (Category::Neutral, "neutral"),
        (Category::Player, "player"),
        (Category::Ambient, "ambient"),
        (Category::Ui, "ui"),
    ];
    for (category, name) in categories {
        same(json!(category), json!(name));
    }
    let flame = effect::particle("flame", LEVEL, at.block().up(1).center() - Vec3::new(0.0, 0.5, 0.0));
    let half = Vec3::new(0.5, 0.5, 0.5);
    same(g.example("effect.particle", 0, || flame.clone().delta(half).count(20).run()), 2);
    let wanted = json!({
        "op": "effect.particle", "particle": "flame", "level": LEVEL, "pos": [8.5, 62, 8.5], "speed": 0.1,
        "force": true, "players": []
    });
    same(g.asks(wanted, json!(0), || flame.speed(0.1).force().to([]).run()), 0);
}

#[test]
fn commands_are_run() {
    let mut g = Fake::new();
    let alex = id("b50ad385-829d-3141-a216-7e7d7539ba7f");
    let cows = command::line("execute if entity @e[type=cow,distance=..10]").by(alex);
    let half = Vec3::new(0.5, 64.0, 0.5);
    let ran = g.example("command.run", 0, || cows.level(Level::Nether).pos(half).rotation(Rotation::default()).run());
    same((ran.result, ran.feedback, ran.errors), (3, vec!["Test passed. Count: 3".into()], vec![]));
    let failed = json!({"result": 0, "feedback": [], "errors": ["Unknown command"]});
    let ran = g.asks(json!({"op": "command.run", "command": "x"}), failed, || command::run("x"));
    same((ran.result, ran.errors.len()), (0, 1));
}

/// A command with every type of argument, and one with several forms.
#[derive(Default)]
struct Shop {
    prices: Vec<(String, i32)>,
}

type Everything = (String, String, i32, f64, bool, String, Option<bool>, Option<String>);
type Places = (Uuid, Vec<Uuid>, Vec<Uuid>, Vec3, BlockPos, Block, Option<Item>);

fn shop(on: &mut Handlers<Shop>) -> Result<Shop> {
    on.command("heal").description("Heals players").permission(Permission::Gamemasters).run(
        (players("who"), number("amount", 0.5..=1024.0).optional()),
        |_, _, (who, amount)| {
            let amount = amount.unwrap_or(20.0);
            for player in &who {
                entity::heal(*player, amount)?;
            }
            Ok::<_, voxelcraft_mod::Error>(Reply::new().result(who.len() as i32).feedback(format!("{amount} each")))
        },
    );
    on.command("shop")
        .run((), |shop, by: Caller, ()| {
            by.a_player()?;
            Ok::<_, voxelcraft_mod::Error>(shop.prices.len() as i32)
        })
        .sub("price", (item("item"), int("gems", 1..=999)), Shop::price)
        .sub("price of", item("item"), |shop, _, item: Item| {
            let price = shop.prices.iter().find(|(id, _)| *id == item.id).ok_or("It isn't for sale")?;
            Ok::<_, &str>(format!("{} gems", price.1))
        })
        .sub("close", (), |shop, _, ()| shop.prices.clear());
    on.command("everything").run(
        (
            word("w"),
            text("t"),
            int("i", ..=5),
            number("n", ..),
            boolean("b"),
            choice("c", ["on", "off"]),
            literal("l").optional(),
            greedy("g").optional(),
        ),
        |_, _, all: Everything| format!("{all:?}"),
    );
    on.command("places").run(
        (player("p"), players("ps"), entities("es"), pos("at"), block_pos("on"), block("b"), item("i").optional()),
        |_, _, all: Places| info!("{all:?}"),
    );
    on.command("one").run(command::entity("e"), |_, by, who| assert_eq!((by.entity, by.player), (Some(who), None)));
    Ok(Shop::default())
}

impl Shop {
    fn price(&mut self, _: Caller, (item, gems): (Item, i32)) -> &'static str {
        self.prices.push((item.id, gems));
        "Noted"
    }
}

#[test]
fn commands_are_registered_as_the_reference_says() {
    let mut game = Game::server(shop);
    let calls = game.take_calls();
    let registered: Vec<&Value> = calls.iter().filter(|c| c["op"] == "command.register").collect();
    same(calls.iter().filter(|c| c["op"] == "events.subscribe").count(), 0);
    let text = include_str!("../../../docs/mods.md");
    let example = |start: &str| -> Value {
        let at = text.find(start).unwrap_or_else(|| panic!("docs/mods.md has no {start}"));
        serde_json::Deserializer::from_str(&text[at..]).into_iter().next().unwrap().unwrap()
    };
    let mut heal = example(r#"{"op": "command.register", "name": "heal""#);
    // One form is a list of one.
    heal["forms"] = json!([heal["args"].take()]);
    same(plain(registered[0]), plain(&heal));
    same(
        plain(registered[1]),
        plain(&json!({"op": "command.register", "name": "shop", "permission": 0, "forms": [
            [],
            [{"name": "price", "type": "literal"}, {"name": "item", "type": "item"},
             {"name": "gems", "type": "int", "min": 1, "max": 999}],
            [{"name": "price", "type": "literal"}, {"name": "of", "type": "literal"}, {"name": "item", "type": "item"}],
            [{"name": "close", "type": "literal"}]
        ]})),
    );
    same(
        plain(&registered[2]["forms"][0]),
        plain(&json!([
            {"name": "w", "type": "word"}, {"name": "t", "type": "text"}, {"name": "i", "type": "int", "max": 5},
            {"name": "n", "type": "number"}, {"name": "b", "type": "bool"},
            {"name": "c", "type": "choice", "choices": ["on", "off"]},
            {"name": "l", "type": "literal", "optional": true}, {"name": "g", "type": "greedy", "optional": true}
        ])),
    );
    let types: Vec<&str> =
        registered[3]["forms"][0].as_array().unwrap().iter().map(|a| a["type"].as_str().unwrap()).collect();
    same(types, vec!["player", "players", "entities", "pos", "block_pos", "block", "item"]);
    same(&registered[4]["forms"][0][0]["type"], &json!("entity"));
}

#[test]
fn a_command_gets_its_values_and_answers() {
    let mut game = Game::server(shop);
    let alex = id("b50ad385-829d-3141-a216-7e7d7539ba7f");
    game.reply("entity.heal", |a| if a["entity"] == BOB { Err("it is dead".into()) } else { Ok(json!(20.0)) });
    let healed = |n, text: &str| Ok(Reply::new().result(n).feedback(text));
    let heal = json!({"who": [alex, PIG], "amount": 4.0});
    same(game.run_command("heal", alex, heal), healed(2, "4 each"));
    same(game.run_command("heal", alex, json!({"who": [alex]})), healed(1, "20 each"));
    let dead = game.run_command("heal", alex, json!({"who": [BOB]}));
    same(dead, Err("entity.heal: it is dead".into()));

    same(game.run_command("shop", None, json!({})), Err("Only a player can do that".into()));
    let bread = json!({"id": "minecraft:bread", "count": 1});
    let price = json!({"price": true, "item": bread, "gems": 5});
    same(game.run_command("shop", alex, price), Ok(Reply::new().feedback("Noted")));
    same(game.run_command("shop", alex, json!({})), Ok(Reply::new().result(1)));
    let of = |item: &str| json!({"price": true, "of": true, "item": {"id": item, "count": 1}});
    same(game.run_command("shop", alex, of("minecraft:bread")), Ok(Reply::new().feedback("5 gems")));
    same(game.run_command("shop", alex, of("minecraft:dirt")), Err("It isn't for sale".into()));
    same(game.run_command("shop", alex, json!({"close": true})), Ok(Reply::new()));
    same(game.run_command("shop", alex, json!({})), Ok(Reply::new().result(0)));

    let mut all = json!({"w": "a", "t": "b c", "i": -5, "n": 2, "b": false, "c": "off"});
    let said = |text: &str| Ok(Reply::new().feedback(text));
    same(game.run_command("everything", None, all.clone()), said(r#"("a", "b c", -5, 2.0, false, "off", None, None)"#));
    (all["l"], all["g"]) = (json!(true), json!("the rest"));
    let whole = r#"("a", "b c", -5, 2.0, false, "off", Some(true), Some("the rest"))"#;
    same(game.run_command("everything", None, all), said(whole));
    let places = json!({
        "p": PIG, "ps": [], "es": [BOB], "at": [0.5, 1, 2], "on": [1, 2, 3],
        "b": {"id": "minecraft:oak_log", "properties": {"axis": "x"}}, "i": bread
    });
    same(game.run_command("places", None, places), Ok(Reply::new()));
    let line = &game.log()[0];
    assert!(line.contains("Block {") && line.contains("Some(Item {") && line.contains(BOB), "{line}");
    // An entity runs it: `/execute as @e[type=pig] run one @s`.
    game.send(json!({
        "event": "command.called", "command": "one", "args": {"e": PIG}, "entity": PIG, "permission": 2,
        "level": "minecraft:the_end", "pos": [0, 1, 2], "rotation": [90, 0]
    }));

    // What the game would only do in another version.
    let wrong = game.run_command("shop", None, json!({"price": true})).unwrap_err();
    assert!(wrong.contains("doesn't know the arguments"), "{wrong}");
    let wrong = game.run_command("heal", None, json!({"who": 5})).unwrap_err();
    assert!(wrong.contains("another form than expected"), "{wrong}");
    assert!(game.trouble().is_empty(), "{:?}", game.trouble());
}

/// The example of the reference: what is sent when a command runs.
#[test]
fn the_references_command_reads() {
    let text = include_str!("../../../docs/mods.md");
    let at = text.find(r#"{"event": "command.called""#).unwrap();
    let event: Value = serde_json::Deserializer::from_str(&text[at..]).into_iter().next().unwrap().unwrap();
    fn start(on: &mut Handlers) -> Result {
        on.command("heal").run((players("who"), number("amount", ..)), |_, by, (who, amount)| {
            assert_eq!((by.tick, by.command.as_str(), by.permission), (1200, "heal", Permission::Gamemasters));
            assert_eq!((by.player, by.entity, by.level), (Some(who[0]), None, LEVEL));
            assert_eq!((by.pos, by.rotation), (Vec3::new(8.5, 61.0, 8.5), Rotation::new(90.0, 0.0)));
            info!("{amount}");
        });
        Ok(())
    }
    let mut game = Game::server(start);
    game.send(event);
    same(game.log(), vec!["4".into()]);
    for (level, permission) in [(0, Permission::Everyone), (3, Permission::Admins), (4, Permission::Owners)] {
        same(serde_json::from_value(json!(level)).ok(), Some(permission));
    }
    assert!(serde_json::from_value::<Permission>(json!(5)).is_err());
}

#[test]
#[should_panic(expected = "the mod can't start: the command go: two ways to write it have arguments of the same names")]
fn forms_that_cant_be_told_apart_stop_the_mod() {
    fn start(on: &mut Handlers) -> Result {
        on.command("go").run(word("where"), |_, _, _| {}).run(pos("where"), |_, _, _| {});
        Ok(())
    }
    Game::server(start);
}

#[test]
#[should_panic(expected = "the mod can't start: the command go: one way to write it has \"home\" twice")]
fn a_word_and_an_argument_of_one_name_stop_the_mod() {
    fn start(on: &mut Handlers) -> Result {
        on.command("go").sub("home", word("home"), |_, _, _| {});
        Ok(())
    }
    Game::server(start);
}

#[test]
#[should_panic(expected = "the mod can't start: the command go: nothing runs")]
fn a_command_without_a_function_stops_the_mod() {
    fn start(on: &mut Handlers) -> Result {
        on.command("go").description("Goes");
        Ok(())
    }
    Game::server(start);
}

#[test]
#[should_panic(expected = "the mod can't start: command.register: \\\"name\\\" must be")]
fn a_command_the_game_refuses_stops_the_mod() {
    fn start(on: &mut Handlers) -> Result {
        on.command("Go").run((), |_, _, ()| {});
        Ok(())
    }
    let mut game = Game::new();
    game.reply("command.register", |_| Err("\\\"name\\\" must be".into()));
    game.start_server(start);
}
