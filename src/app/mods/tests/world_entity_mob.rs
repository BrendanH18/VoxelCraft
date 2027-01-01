//! v1.13 Track 6: the `world`, `entity` and `mob` operations in real games:
//! a dedicated server with a guest, a host with a controller's seat, blasts
//! in both kinds of level, what a save keeps, and thousands of odd requests.

use super::*;
use glam::IVec3;
use voxelcraft::commands::offline_uuid;
use voxelcraft::lan::Connection;

const HERE: &str = "minecraft:overworld";
const NETHER: &str = "minecraft:the_nether";

/// Runs one operation on the whole game, as a delivery between ticks does.
fn run(game: &mut Game, request: Value) -> Result<Value, String> {
    let mods = game.mods.server.clone();
    let mut view = game.mod_view();
    mods.refill();
    let reply = game.with_command_server(None, |server, _| {
        mods.call("puppet", Event::Message, request, Some(Access { server, view: &mut view }))
    });
    game.apply_mod_changes(view);
    game.apply_command_outputs();
    let reply = reply.unwrap()?.unwrap();
    match reply.get("ok") {
        Some(value) => Ok(value.clone()),
        None => Err(reply["error"].as_str().unwrap().to_owned()),
    }
}

#[track_caller]
fn ok(game: &mut Game, request: Value) -> Value {
    let shown = request.to_string();
    run(game, request).unwrap_or_else(|e| panic!("{shown}: {e}"))
}

/// Keeps the blocks around a place loaded, and ticks until they are in.
fn load(game: &mut Game, guest: &mut Option<Connection>, level: &str, pos: [i32; 3]) {
    let [x, _, z] = pos;
    let forceload = format!("forceload add {} {} {} {}", x - 24, z - 24, x + 24, z + 24);
    game.run_console_command(&format!("execute in {level} run {forceload}"));
    let around = |x: i32, z: i32| json!([pos[0] + x, pos[1], pos[2] + z]);
    let start = Instant::now();
    loop {
        let there = [(-12, -12), (12, -12), (-12, 12), (12, 12)]
            .map(|(x, z)| ok(game, json!({"op": "world.is_loaded", "level": level, "pos": around(x, z)})) == true);
        if there == [true; 4] {
            // The entities of a chunk come in the tick after its blocks.
            step(game, guest);
            return;
        }
        assert!(start.elapsed().as_secs() < 60, "{level} {pos:?} loads");
        step(game, guest);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Ticks until nobody is between two levels.
fn arrive(game: &mut Game, guest: &mut Option<Connection>) {
    let start = Instant::now();
    while !game.player_trips.is_empty() {
        assert!(start.elapsed().as_secs() < 60, "they arrive");
        step(game, guest);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// What `Game::server_step` does for each tick, and the guest's own side.
fn step(game: &mut Game, guest: &mut Option<Connection>) {
    game.poll_lan();
    let centers = game.agents.chunk_loading_positions(&game.gamerules);
    game.world.set_player_centers(&centers);
    game.world.update_background();
    game.world.update_block_light();
    game.tick();
    if let Some(guest) = guest {
        // The host gives up a guest who says nothing for 15 s.
        let _ = guest.send(Packet::Input(Default::default()));
        let _ = guest.poll();
    }
}

/// A stone floor in the empty air over a place, and where to stand on it.
fn floor(game: &mut Game, guest: &mut Option<Connection>, level: &str, [x, y, z]: [i32; 3]) -> [f64; 3] {
    load(game, guest, level, [x, y, z]);
    let (from, to) = ([x - 10, y - 1, z - 10], [x + 10, y - 1, z + 10]);
    ok(game, json!({"op": "world.fill", "level": level, "from": from, "to": [x + 10, y + 9, z + 10], "block": "air"}));
    ok(game, json!({"op": "world.fill", "level": level, "from": from, "to": to, "block": "stone"}));
    [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]
}

fn server(name: &str) -> (Folder, Game) {
    let f = Folder::new(name);
    f.add("puppet", &puppet());
    let game = start_test_server(&f.0);
    (f, game)
}

/// The block column the server's spawn is in, high up.
fn high(game: &Game) -> [i32; 3] {
    let spawn = game.world_spawn;
    [spawn.x, 200, spawn.z]
}

/// v1.16 Track 0: land a mod's command marks is in for the mod's next
/// operation, which doesn't load any itself, and as soon as the mod runs
/// after a restart.
#[test]
fn a_mod_finds_the_land_it_keeps_loaded() {
    let (f, mut game) = server("op-kept");
    let at = json!([1010, 100, 1000]);
    let on = |op: &str, level: &str| json!({"op": op, "level": level, "pos": at});
    for level in [HERE, NETHER] {
        assert_eq!(ok(&mut game, on("world.is_loaded", level)), false);
        let line = format!("execute in {level} run forceload add 1010 1000");
        let ran = ok(&mut game, json!({"op": "command.run", "command": line}));
        assert_eq!(ran["errors"], json!([]), "{ran}");
        assert_eq!(ok(&mut game, on("world.is_loaded", level)), true);
        let mut gold = on("world.set_block", level);
        gold["block"] = json!("gold_block");
        ok(&mut game, gold);
    }
    assert!(game.stop_server());
    drop(game);
    let mut game = start_test_server(&f.0);
    for level in [HERE, NETHER] {
        assert_eq!(ok(&mut game, on("world.block", level))["id"], "minecraft:gold_block");
    }
    assert!(game.stop_server());
}

#[test]
fn a_guest_is_an_entity_like_any_other() {
    let (f, mut game) = server("op-guest");
    let mut alex = Some(join_player(&mut game, "Alex"));
    let id = offline_uuid("Alex");
    let on = |op: &str, more: Value| {
        let mut request = json!({"op": format!("entity.{op}"), "entity": id});
        request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        request
    };
    let at = high(&game);
    let stand = floor(&mut game, &mut alex, HERE, at);
    ok(&mut game, on("teleport", json!({"pos": stand, "rotation": [90, 0]})));
    step(&mut game, &mut alex);
    let there = ok(&mut game, on("get", json!({})));
    assert_eq!((&there["type"], &there["name"]), (&json!("minecraft:player"), &json!("Alex")));
    assert_eq!((&there["pos"], &there["level"]), (&json!(stand), &json!(HERE)));
    let found = ok(&mut game, json!({"op": "entity.find", "level": HERE, "type": "minecraft:player"}));
    assert_eq!(found.as_array().unwrap().len(), 1, "a server has no host");

    // A push throws the guest up, and the server moves them.
    assert_eq!(ok(&mut game, on("velocity", json!({"velocity": [0, 0.8, 0]}))), json!([0.0, 0.8, 0.0]));
    step(&mut game, &mut alex);
    let up = ok(&mut game, on("get", json!({})))["pos"][1].as_f64().unwrap();
    assert!(up > stand[1] + 0.3, "{up}");
    ok(&mut game, on("teleport", json!({"pos": stand})));

    assert_eq!(ok(&mut game, on("hurt", json!({"amount": 5, "type": "magic"}))), true);
    assert_eq!(game.agents.players["Alex"].agent.session.vitals.health, 15.0);
    assert_eq!(ok(&mut game, on("heal", json!({"amount": 2}))), 17.0);
    assert_eq!(ok(&mut game, on("effect", json!({"effect": "jump_boost", "infinite": true, "amplifier": 1}))), true);
    assert_eq!(ok(&mut game, on("tag", json!({"tag": "vip"}))), true);
    let set = json!({"attribute": "max_health", "base": 40});
    assert_eq!(ok(&mut game, on("set_attribute", set))["value"], 40.0);
    assert!(run(&mut game, on("remove", json!({}))).unwrap_err().contains("a player can't be removed"));
    let pig = ok(&mut game, json!({"op": "entity.summon", "level": HERE, "pos": stand, "type": "pig"}));
    assert_eq!(ok(&mut game, on("ride", json!({"vehicle": pig}))), true);
    step(&mut game, &mut alex);
    assert_eq!(ok(&mut game, on("get", json!({})))["vehicle"], pig);
    assert_eq!(ok(&mut game, on("ride", json!({"vehicle": null}))), true);

    // To another level, where everything still reaches them. There is only
    // air at that height, so the floor comes first: while the land around it
    // loads they would fall and be hurt.
    game.open_level(Dimension::Nether);
    let stand = floor(&mut game, &mut alex, NETHER, [8, 100, 8]);
    ok(&mut game, on("teleport", json!({"pos": stand, "level": NETHER})));
    assert!(run(&mut game, on("get", json!({}))).unwrap_err().contains("no player"), "on the way");
    arrive(&mut game, &mut alex);
    step(&mut game, &mut alex);
    let there = ok(&mut game, on("get", json!({})));
    assert_eq!((&there["level"], &there["pos"]), (&json!(NETHER), &json!(stand)));
    assert_eq!(there["tags"], json!(["vip"]));
    // They heal by themselves as well while chunks load.
    let health = there["health"].as_f64().unwrap();
    assert!((17.0..=20.0).contains(&health), "{health}");
    // Past the ticks in which the last hit protects from another.
    for _ in 0..20 {
        step(&mut game, &mut alex);
    }
    assert_eq!(ok(&mut game, on("hurt", json!({"amount": 5, "type": "magic"}))), true);
    let health = ok(&mut game, on("get", json!({})))["health"].as_f64().unwrap();
    let found = ok(&mut game, json!({"op": "entity.find", "level": NETHER, "tag": "vip"}));
    assert_eq!(found[0]["uuid"], json!(id));
    assert_eq!(ok(&mut game, json!({"op": "entity.find", "level": HERE, "tag": "vip"})), json!([]));
    assert!(game.stop_server());
    drop((game, alex));

    // All of it is there when they are back.
    let mut game = start_test_server(&f.0);
    let mut alex = Some(join_player(&mut game, "Alex"));
    step(&mut game, &mut alex);
    let there = ok(&mut game, on("get", json!({})));
    assert_eq!((&there["level"], &there["tags"]), (&json!(NETHER), &json!(["vip"])));
    assert_eq!(there["max_health"], 40.0);
    let after = there["health"].as_f64().unwrap();
    assert!((health..health + 2.0).contains(&after), "{health}, then {after}");
    assert_eq!(ok(&mut game, on("clear_effect", json!({"effect": "jump_boost"}))), true);
    assert!(game.stop_server());
}

#[test]
fn the_host_and_a_controllers_player_are_too() {
    let (_f, mut game) = server("op-host");
    let mut alex = Some(join_player(&mut game, "Alex"));
    // A desktop host, without a window.
    game.server = None;
    game.lan.profile = "Host".into();
    game.virtual_pad("none");
    let at = high(&game);
    let stand = floor(&mut game, &mut alex, HERE, at);
    let players = ["Host", "Player2", "Alex"].map(offline_uuid);
    for (i, id) in players.iter().enumerate() {
        let on = |op: &str, more: Value| {
            let mut request = json!({"op": format!("entity.{op}"), "entity": id});
            request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            request
        };
        let spot = json!([stand[0] + 3.0 * i as f64, stand[1], stand[2]]);
        ok(&mut game, on("teleport", json!({"pos": spot})));
        assert_eq!(ok(&mut game, on("get", json!({})))["pos"], spot);
        assert_eq!(ok(&mut game, on("hurt", json!({"amount": 3, "type": "magic"}))), true, "{i}");
        assert_eq!(ok(&mut game, on("heal", json!({"amount": 1}))), 18.0);
        assert_eq!(ok(&mut game, on("effect", json!({"effect": "speed"}))), true);
        assert_eq!(ok(&mut game, on("tag", json!({"tag": format!("p{i}")}))), true);
        let set = json!({"attribute": "scale", "base": 0.5});
        assert_eq!(ok(&mut game, on("set_attribute", set))["value"], 0.5);
        assert!(run(&mut game, on("remove", json!({}))).is_err());
    }
    game.tick();
    let find = json!({"op": "entity.find", "level": HERE, "type": "player", "center": stand});
    let found = ok(&mut game, find);
    let names: Vec<_> = found.as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Host", "Player2", "Alex"]);
    assert_eq!(found[1]["tags"], json!(["p1"]));
    // The guest alone goes to the other level.
    ok(&mut game, json!({"op": "entity.teleport", "entity": players[2], "pos": [0, 100, 0], "level": NETHER}));
    let level = |game: &mut Game, id: &str| ok(game, json!({"op": "entity.get", "entity": id}))["level"].clone();
    arrive(&mut game, &mut alex);
    assert_eq!([&players[0], &players[2]].map(|id| level(&mut game, id)), [HERE, NETHER]);
}

#[test]
fn a_blast_breaks_hurts_and_credits_in_either_level() {
    let (_f, mut game) = server("op-blast");
    let mut alex = Some(join_player(&mut game, "Alex"));
    game.open_level(Dimension::Nether);
    let at = high(&game);
    for (level, at) in [(HERE, at), (NETHER, [8, 100, 8])] {
        let stand = floor(&mut game, &mut alex, level, at);
        // Enough that some of it surely drops: a blast destroys two in three.
        let (from, to) = ([at[0] - 5, at[1] - 4, at[2] - 5], [at[0] + 5, at[1] - 1, at[2] + 5]);
        ok(&mut game, json!({"op": "world.fill", "level": level, "from": from, "to": to, "block": "netherrack"}));
        let block = |x: i32| json!({"op": "world.block", "level": level, "pos": [at[0] + x, at[1] - 1, at[2]]});
        let cow =
            json!({"op": "entity.summon", "level": level, "pos": [stand[0] + 2.0, stand[1], stand[2]], "type": "cow"});
        let cow = ok(&mut game, cow);
        let mut blast = json!({"op": "world.explode", "level": level, "pos": stand, "power": 3, "break_blocks": false});
        ok(&mut game, blast.clone());
        assert_eq!(ok(&mut game, block(0))["id"], "minecraft:netherrack", "{level}");
        let health =
            |game: &mut Game| run(game, json!({"op": "entity.get", "entity": cow})).map(|e| e["health"].as_f64());
        assert!(health(&mut game).unwrap() < Some(10.0), "{level}: it hurts all the same");
        blast["break_blocks"] = json!(true);
        blast["fire"] = json!(true);
        blast["by"] = json!(offline_uuid("Alex"));
        ok(&mut game, blast);
        assert_eq!(ok(&mut game, block(0))["id"], "minecraft:air", "{level}");
        assert!(health(&mut game).unwrap_or(Some(0.0)) <= Some(0.0), "{level}: it died");
        // Drops are thrown at the next tick.
        step(&mut game, &mut alex);
        let near = json!({"op": "entity.find", "level": level, "type": "item", "center": stand, "radius": 12});
        assert_ne!(ok(&mut game, near), json!([]), "{level}: blocks dropped");
        let (from, to) = ([at[0] - 8, at[1] - 1, at[2] - 8], [at[0] + 8, at[1] + 3, at[2] + 8]);
        let fire = json!({"op": "world.find_blocks", "level": level, "from": from, "to": to,
            "block": ["fire", "soul_fire"]});
        assert_ne!(ok(&mut game, fire), json!([]), "{level}: it set fires");
    }
}

/// Everything the operations make and change is there after a restart.
#[test]
fn what_operations_change_is_saved() {
    let (f, mut game) = server("op-save");
    let mut none = None;
    let at = high(&game);
    let stand = floor(&mut game, &mut none, HERE, at);
    let [x, y, z] = at;
    let near = |dx: i32, dz: i32| json!([x + dx, y, z + dz]);
    for (pos, block, data) in [
        (
            near(1, 0),
            "chest",
            json!({"Items": [{"Slot": 4, "id": "minecraft:diamond", "count": 9}], "CustomName": "Box"}),
        ),
        (near(3, 0), "oak_sign", json!({"front_text": {"messages": ["one", "", "", "four"]}})),
        (near(5, 0), "spawner", json!({"SpawnData": {"entity": {"id": "minecraft:blaze"}}})),
    ] {
        ok(&mut game, json!({"op": "world.set_block", "level": HERE, "pos": pos, "block": block, "data": data}));
    }
    let data = json!({"CustomName": "Bob", "PersistenceRequired": true, "NoAI": true,
        "equipment": {"mainhand": {"id": "minecraft:iron_sword", "count": 1, "components": {"minecraft:damage": 7}}}});
    let zombie =
        ok(&mut game, json!({"op": "entity.summon", "level": HERE, "pos": stand, "type": "husk", "data": data}));
    let horse = json!([stand[0], stand[1], stand[2] + 4.0]);
    let horse = json!({"op": "entity.summon", "level": HERE, "pos": horse, "type": "horse", "data": {"Tame": true, "NoAI": true}});
    let horse = ok(&mut game, horse);
    for request in [
        json!({"op": "entity.tag", "entity": zombie, "tag": "boss"}),
        json!({"op": "entity.effect", "entity": zombie, "effect": "speed", "infinite": true}),
        json!({"op": "entity.set_attribute", "entity": zombie, "attribute": "max_health", "base": 50,
            "add": {"id": "my_mod:boost", "amount": 10, "operation": "add_value"}}),
        json!({"op": "entity.heal", "entity": zombie, "amount": 100}),
        json!({"op": "entity.ride", "entity": zombie, "vehicle": horse}),
    ] {
        ok(&mut game, request);
    }
    let drop = json!([stand[0] - 5.0, stand[1], stand[2]]);
    let item =
        json!({"op": "world.drop_item", "level": HERE, "pos": drop, "item": {"id": "minecraft:emerald", "count": 7}});
    let item = ok(&mut game, item);
    let reads: Vec<Value> = [near(1, 0), near(3, 0), near(5, 0)]
        .into_iter()
        .map(|pos| json!({"op": "world.block_data", "level": HERE, "pos": pos, "as": "snbt"}))
        .chain([
            json!({"op": "entity.attribute", "entity": zombie, "attribute": "max_health"}),
            json!({"op": "world.block", "level": HERE, "pos": [x, y - 1, z]}),
        ])
        .collect();
    let before: Vec<Value> = reads.iter().map(|r| ok(&mut game, r.clone())).collect();
    game.tick();
    assert!(game.stop_server());
    drop_game(game);

    let mut game = start_test_server(&f.0);
    load(&mut game, &mut none, HERE, at);
    let after: Vec<Value> = reads.iter().map(|r| ok(&mut game, r.clone())).collect();
    assert_eq!(after, before);
    assert!(before[0].as_str().unwrap().contains("diamond") && before[2].as_str().unwrap().contains("blaze"));
    let told = ok(&mut game, json!({"op": "entity.get", "entity": zombie}));
    assert_eq!((&told["name"], &told["tags"], &told["health"]), (&json!("Bob"), &json!(["boss"]), &json!(60.0)));
    assert_eq!(told["vehicle"], horse);
    let gear = ok(&mut game, json!({"op": "entity.data", "entity": zombie}));
    assert_eq!(gear["equipment"]["mainhand"]["components"]["minecraft:damage"], 7);
    assert_eq!(gear["active_effects"][0]["id"], "minecraft:speed");
    let stack = ok(&mut game, json!({"op": "entity.data", "entity": item}));
    assert_eq!(stack["Item"], json!({"id": "minecraft:emerald", "count": 7}));
    assert!(game.stop_server());
}

fn drop_game(game: Game) {
    drop(game);
}

/// `xorshift64`: the same requests each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn pick(&mut self, from: &[Value]) -> Value {
        from[self.below(from.len())].clone()
    }
}

/// Every operation of the three groups with what it takes.
const REQUESTS: &[(&str, &[&str])] = &[
    ("world.block", &["level", "pos"]),
    ("world.set_block", &["level", "pos", "block", "mode", "data"]),
    ("world.fill", &["level", "from", "to", "block", "mode", "filter"]),
    ("world.state_id", &["block"]),
    ("world.level_number", &["level"]),
    ("world.block_data", &["level", "pos", "as"]),
    ("world.set_block_data", &["level", "pos", "data"]),
    ("world.biome", &["level", "pos"]),
    ("world.light", &["level", "pos"]),
    ("world.height", &["level", "x", "z", "map"]),
    ("world.is_loaded", &["level", "pos"]),
    ("world.raycast", &["level", "from", "direction", "distance", "fluids", "entities", "ignore"]),
    ("world.explode", &["level", "pos", "power", "fire", "break_blocks", "by"]),
    ("world.drop_item", &["level", "pos", "item", "velocity", "pickup_delay"]),
    ("world.find_blocks", &["level", "from", "to", "block", "limit"]),
    ("entity.get", &["entity"]),
    ("entity.find", &["level", "type", "tag", "from", "to", "center", "radius", "limit", "sort"]),
    ("entity.summon", &["level", "pos", "type", "data", "rotation"]),
    ("entity.remove", &["entity"]),
    ("entity.teleport", &["entity", "pos", "level", "rotation"]),
    ("entity.velocity", &["entity", "velocity", "add"]),
    ("entity.hurt", &["entity", "amount", "type", "by"]),
    ("entity.heal", &["entity", "amount"]),
    ("entity.data", &["entity", "as"]),
    ("entity.merge_data", &["entity", "data"]),
    ("entity.effect", &["entity", "effect", "ticks", "infinite", "amplifier", "particles"]),
    ("entity.clear_effect", &["entity", "effect"]),
    ("entity.attribute", &["entity", "attribute"]),
    ("entity.set_attribute", &["entity", "attribute", "base", "reset", "remove", "add"]),
    ("entity.tag", &["entity", "tag"]),
    ("entity.untag", &["entity", "tag"]),
    ("entity.ride", &["entity", "vehicle"]),
    ("mob.intent", &["entity", "move_to", "look_at", "attack", "stop", "speed", "within"]),
    ("mob.clear_intent", &["entity"]),
    ("mob.variant", &["entity", "variant"]),
];

/// Something an argument could be: often what it should be, else anything.
fn odd(dice: &mut Dice, name: &str, at: [i32; 3], ids: &[Value]) -> Value {
    if dice.below(5) == 0 {
        let deep = |n: usize| (0..n).fold(json!(1), |v, _| json!([v]));
        return match dice.below(16) {
            0 => json!(null),
            1 => json!(f64::MAX),
            2 => json!(-1e308),
            3 => json!(i64::MIN),
            4 => json!(u64::MAX),
            5 => json!(""),
            6 => json!("é☃\u{0}\n"),
            7 => json!("x".repeat(3000)),
            8 => json!([]),
            9 => json!({}),
            10 => deep(100),
            11 => json!([i32::MAX, i32::MIN, i32::MAX]),
            12 => json!([1e300, -1e300, 5e-324]),
            13 => json!({"id": {"id": []}, "properties": {"": ""}, "components": {"minecraft:container": 3}}),
            14 => json!(true),
            _ => json!(["minecraft:stone", null, 3]),
        };
    }
    let near = |dice: &mut Dice, by: usize| {
        let mut n = |i: usize| at[i] + dice.below(2 * by + 1) as i32 - by as i32;
        [n(0), n(1), n(2)]
    };
    match name {
        "level" => dice.pick(&[json!(HERE), json!(HERE), json!(HERE), json!(NETHER), json!("minecraft:the_end")]),
        "pos" | "from" | "to" | "center" | "move_to" | "look_at" if dice.below(4) > 0 => json!(near(dice, 9)),
        "move_to" | "look_at" | "attack" | "entity" | "by" | "vehicle" => dice.pick(ids),
        "ignore" => json!([dice.pick(ids)]),
        "pos" | "from" | "to" | "center" => {
            let p = near(dice, 40);
            json!(p.map(|n| f64::from(n) + 0.37))
        }
        "x" | "z" => json!(near(dice, 40)[if name == "x" { 0 } else { 2 }]),
        "block" | "filter" => dice.pick(&[
            json!("stone"),
            json!("air"),
            json!("water"),
            json!("chest"),
            json!("sand"),
            json!("spawner"),
            json!("oak_door[half=upper]"),
            json!("tnt"),
            json!("redstone_block"),
            json!("observer"),
            json!("sticky_piston[extended=true]"),
            json!("piston_head"),
            json!("nether_portal"),
            json!("red_bed[part=head]"),
            json!("command_block"),
            json!("lectern[has_book=true]"),
            json!("#minecraft:logs"),
            json!({"id": "oak_sign", "properties": {"rotation": 7}}),
            json!({"id": "oak_stairs", "properties": {"rotation": "7"}}),
        ]),
        "mode" => dice.pick(&["replace", "destroy", "keep", "strict", "hollow", "outline", "odd"].map(|m| json!(m))),
        "data" => dice.pick(&[
            json!({"Items": [{"Slot": 3, "id": "minecraft:stone", "count": 64}, {"Slot": 255, "id": "a", "count": -5}]}),
            json!("{Items:[{Slot:-1b,id:\"minecraft:bundle\",count:127,components:{\"minecraft:bundle_contents\":[{}]}}]}"),
            json!({"Health": -5, "Age": i32::MIN, "Tags": ["a", "", "b c", 5], "Fire": 1e30, "Air": -9999999}),
            json!({"Health": 1e38, "Motion": [1e30, 0, -1e30], "Rotation": [1e30, 1e30], "Pos": [1, 2, 3]}),
            json!({"UUID": [1, 2, 3, 4], "Passengers": [{"id": "minecraft:pig"}], "active_effects": [{"id": "x"}]}),
            json!("{UUID:[I;0,0,0,0],Size:100000,CustomName:[],attributes:[{id:\"minecraft:scale\",base:1e300d}]}"),
            json!({"front_text": {"messages": ["a", 5, null, {"text": "b", "extra": ["c"]}], "color": "no"}}),
            json!({"SpawnData": {"entity": {"id": "minecraft:pig"}}, "Delay": -1}),
            json!({"Items": null, "Color": 99, "Variant": -3, "variant": "minecraft:none", "powered": 3}),
            json!({"attributes": [{"id": "minecraft:max_health", "base": -1e9}], "equipment": {"head": {"id": "stone"}}}),
            json!("{AngerTime:2147483647,DeathTime:32767s,HurtTime:-1s,FallDistance:1e38f,NoAI:1b}"),
        ]),
        "as" => dice.pick(&[json!("json"), json!("snbt")]),
        "map" => dice.pick(&["world_surface", "motion_blocking", "ocean_floor", "sky"].map(|m| json!(m))),
        "direction" => json!([dice.below(7) as f64 - 3.0, dice.below(7) as f64 - 3.0, dice.below(5) as f64 * 1e-9]),
        "velocity" | "add" if dice.below(3) > 0 => {
            json!([dice.below(21) as f64 - 10.0, dice.below(21) as f64 - 10.0, dice.below(9) as f64 / 7.0])
        }
        "velocity" => json!([0, 1e9, 0]),
        "add" => json!({"id": "odd:mod", "amount": dice.below(20001) as f64 - 10000.0, "operation": "add_value"}),
        "rotation" => json!([dice.below(2000) as f64 - 1000.0, dice.below(200) as f64 - 100.0]),
        "distance" => json!(dice.below(300)),
        "radius" | "amount" | "within" => json!(dice.below(50) as f64 / 2.0),
        "power" => json!(dice.below(9) as f64 / 2.0),
        "speed" => json!(dice.below(9) as f64 / 2.0),
        "base" => json!((dice.below(2001) as f64 - 1000.0) * 1000.0),
        "limit" => json!(dice.below(600)),
        "ticks" | "amplifier" | "pickup_delay" => json!(dice.below(300)),
        "item" => dice.pick(&[
            json!("minecraft:diamond"),
            json!({"id": "minecraft:shulker_box", "components": {"minecraft:container": [{"slot": 300, "item": {}}]}}),
            json!({"id": "minecraft:diamond_sword", "components": {"minecraft:damage": -5, "minecraft:max_damage": 0}}),
            json!({"id": "minecraft:firework_rocket", "count": 64, "components": {"minecraft:fireworks": {"flight_duration": 255}}}),
        ]),
        "type" => dice.pick(
            &[
                "zombie", "pig", "horse", "slime", "ghast", "creeper", "shulker", "wither", "villager", "enderman", "bee",
                "lightning_bolt", "minecraft:player", "item", "#minecraft:undead", "fall", "minecraft:explosion", "odd",
            ]
            .map(|m| json!(m)),
        ),
        "effect" => dice.pick(&["speed", "wither", "instant_damage", "levitation", "raid_omen", "odd"].map(|m| json!(m))),
        "attribute" => dice.pick(&["scale", "max_health", "gravity", "step_height", "jump_strength"].map(|m| json!(m))),
        "tag" => dice.pick(&["a", "b", "c d", "é"].map(|m| json!(m))),
        "remove" => json!("odd:mod"),
        "sort" => dice.pick(&["nearest", "furthest", "none"].map(|m| json!(m))),
        "variant" => dice.pick(&[json!(null), json!("odd:ghoul")]),
        "stop" | "fire" | "break_blocks" | "fluids" | "entities" | "infinite" | "particles" | "reset" => {
            json!(dice.below(2) == 0)
        }
        _ => panic!("{name}"),
    }
}

/// Thousands of odd requests at every operation: each is answered, the mod
/// goes on, the game ticks through what they did and the world saves and
/// opens again.
#[test]
fn odd_requests_leave_the_game_running_and_the_world_whole() {
    let (f, mut game) = server("op-odd");
    let mut alex = Some(join_player(&mut game, "Alex"));
    let at = high(&game);
    let stand = floor(&mut game, &mut alex, HERE, at);
    ok(&mut game, json!({"op": "entity.teleport", "entity": offline_uuid("Alex"), "pos": stand}));
    game.open_level(Dimension::Nether);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut ids = vec![json!(offline_uuid("Alex")), json!("00000000-0000-4000-8000-000000000000"), json!("odd")];
    let mut went = std::collections::BTreeMap::new();
    for i in 0..8_000 {
        let (name, takes) = REQUESTS[i % REQUESTS.len()];
        let mut request = json!({"op": name});
        let least = if matches!(name, "world.set_block" | "world.fill" | "world.raycast") { 0 } else { 1 };
        for (n, arg) in takes.iter().enumerate() {
            // Those that must be there mostly are.
            if n <= least || dice.below(3) > 0 {
                request[*arg] = odd(&mut dice, arg, at, &ids);
            }
        }
        // Few blocks keep data, so half the time one is put there first.
        if name == "world.set_block_data" && (i / REQUESTS.len()).is_multiple_of(2) {
            let chest =
                json!({"op": "world.set_block", "level": request["level"], "pos": request["pos"], "block": "chest"});
            let _ = run(&mut game, chest);
        }
        // Most of the mobs those requests know of are soon dead, so half the
        // time these get living ones.
        if matches!(name, "entity.ride" | "mob.intent") && (i / REQUESTS.len()).is_multiple_of(2) {
            for (arg, mob) in [("entity", "pig"), ("vehicle", "horse")] {
                if takes.contains(&arg) {
                    let summon = json!({"op": "entity.summon", "level": HERE, "pos": stand, "type": mob});
                    request[arg] = run(&mut game, summon).unwrap_or_default();
                }
            }
        }
        let shown = request.to_string();
        let answer = run(&mut game, request);
        assert!(game.mods.server.is_running("puppet"), "{shown}: {answer:?}");
        let (good, all) = went.entry(name).or_insert((0, 0));
        *all += 1;
        *good += u32::from(answer.is_ok());
        if matches!(name, "entity.summon" | "world.drop_item")
            && let Ok(id @ Value::String(_)) = answer
        {
            let at = if ids.len() < 40 { ids.len() } else { 3 + dice.below(37) };
            ids.resize(ids.len().max(at + 1), id.clone());
            ids[at] = id;
        }
        if i % 50 == 0 {
            step(&mut game, &mut alex);
        }
    }
    let never: Vec<_> = went.iter().filter(|(_, (good, _))| *good == 0).collect();
    // No mod's mobs are registered here, but null is always a variant.
    assert!(never.is_empty(), "never went through: {never:?}");
    for _ in 0..40 {
        step(&mut game, &mut alex);
    }
    assert!(game.world.get_block(IVec3::from_array(at)).is_some());
    assert!(game.stop_server(), "it saves");
    drop((game, alex));
    let mut game = start_test_server(&f.0);
    load(&mut game, &mut None, HERE, at);
    for _ in 0..20 {
        game.tick();
    }
    assert!(game.mods.server.is_running("puppet"));
    assert!(game.stop_server(), "and again");
}

mod review;
