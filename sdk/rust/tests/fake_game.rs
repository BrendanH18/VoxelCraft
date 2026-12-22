//! The crate against its fake game: what it sends, what it understands and
//! what it does when something is wrong.

use serde::{Deserialize, Serialize};
use voxelcraft_mod::event::{Chat, Event, Message, PlayerJoin, Tick, Timer};
use voxelcraft_mod::game::{Rule, Weather};
use voxelcraft_mod::testing::Game;
use voxelcraft_mod::{
    Answer, Block, BlockPos, Handlers, Item, Level, Result, State, Uuid, Vec3, block_get, block_set, call, game, info,
    json, net, storage, timer,
};

const ALEX: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

fn nothing(_: &mut Handlers) -> Result {
    Ok(())
}

fn join(name: &str) -> voxelcraft_mod::Value {
    json!({
        "event": "player.join", "tick": 7, "player": ALEX, "name": name,
        "level": "minecraft:the_nether", "pos": [1.5, 64, -3.25], "a_later_field": {"x": 1}
    })
}

fn chat(text: &str) -> voxelcraft_mod::Value {
    json!({
        "event": "before.chat", "player": ALEX, "name": "Alex", "text": text,
        "level": "minecraft:overworld", "pos": [0.5, 64.0, 0.5]
    })
}

#[derive(Default)]
struct Hall {
    names: Vec<String>,
}

fn hall(on: &mut Handlers<Hall>) -> Result<Hall> {
    on.event(|hall, e: PlayerJoin| {
        assert_eq!((e.tick, e.level, e.pos), (7, Level::Nether, Vec3::new(1.5, 64.0, -3.25)));
        assert_eq!(e.player.to_string(), ALEX);
        hall.names.push(e.name);
    });
    on.event(|hall, _: PlayerJoin| storage::set("names", &hall.names));
    on.before(|_, e: &Chat| if e.text.contains("spoiler") { Answer::Cancel } else { Answer::Allow });
    Ok(Hall::default())
}

#[test]
fn handlers_subscribe_and_run_in_order() {
    let mut game = Game::server(hall);
    let calls = game.take_calls();
    assert_eq!(calls[0], json!({"op": "game.side"}));
    assert_eq!(calls[1], json!({"op": "events.subscribe", "events": ["before.chat", "player.join"]}));
    assert_eq!(calls.len(), 2);
    game.send(join("Alex"));
    game.send(join("Sam"));
    assert_eq!(game.stored("names"), Some(json!(["Alex", "Sam"])));
    // Not subscribed, so the game wouldn't send it either.
    game.take_calls();
    game.send(json!({"event": "player.leave"}));
    game.ticks(1);
    assert!(game.take_calls().is_empty() && game.trouble().is_empty());
}

#[test]
fn a_before_event_is_answered() {
    let mut game = Game::server(hall);
    assert_eq!(game.send(chat("hello")), Answer::Allow);
    assert_eq!(game.send(chat("a spoiler")), Answer::Cancel);
    assert_eq!(game.send(chat("hello again")), Answer::Allow);
}

#[test]
fn an_error_in_a_handler_is_logged_and_the_mod_goes_on() {
    fn start(on: &mut Handlers) -> Result {
        on.event(|_, _: PlayerJoin| call("world.explode", json!({})).map(drop));
        on.event(|_, e: PlayerJoin| info!("{}", e.name));
        on.before(|_, _: &Chat| -> Result<Answer> { Err("no idea".into()) });
        Ok(())
    }
    let mut game = Game::server(start);
    game.reply("world.explode", |_| Err("too dangerous".into()));
    game.send(join("Alex"));
    assert_eq!(game.log(), ["player.join: world.explode: too dangerous", "Alex"]);
    assert_eq!(game.send(chat("")), Answer::Allow, "an error refuses nothing");
    assert_eq!(game.trouble()[1], "before.chat: no idea");
    // An event of another form than this crate knows.
    game.send(json!({"event": "player.join", "name": 5}));
    assert!(game.trouble()[2].starts_with("player.join: the event has another form than expected"));
}

#[test]
fn events_without_a_type_and_one_function_for_all() {
    fn start(on: &mut Handlers<u32>) -> Result<u32> {
        on.named("explosion", |_, e| info!("power {}", e["power"]));
        on.before_named("item.used", |_, e| if e["hand"] == "off" { Answer::Cancel } else { Answer::Allow });
        voxelcraft_mod::event::subscribe(&["tick", "a.later.event"])?;
        on.rest(|ticks, e| match e {
            Event::Tick(_) => *ticks += 1,
            Event::Other(e) => info!("{} after {ticks} ticks", e["event"]),
            _ => {}
        });
        Ok(0)
    }
    let mut game = Game::server(start);
    game.ticks(3);
    game.send(json!({"event": "explosion", "power": 4.0}));
    assert_eq!(game.send(json!({"event": "before.item.used", "hand": "off"})), Answer::Cancel);
    assert_eq!(game.send(json!({"event": "before.item.used", "hand": "main"})), Answer::Allow);
    game.send(json!({"event": "a.later.event"}));
    assert_eq!(game.log(), ["power 4.0", "\"a.later.event\" after 3 ticks"]);
}

#[test]
fn watched_blocks_reach_the_handler_that_watches_them() {
    fn start(on: &mut Handlers) -> Result {
        on.block_changed(["minecraft:stone", "tnt"], |_, e| info!("first {}", e.to));
        on.block_changed([String::from("gems:ore")], |_, e| info!("second {} at {:?}", e.from, e.pos));
        Ok(())
    }
    let mut game = Game::server(start);
    let calls = game.take_calls();
    assert_eq!(
        calls[1],
        json!({
            "op": "events.subscribe", "events": ["block.changed"],
            "blocks": ["gems:ore", "minecraft:stone", "minecraft:tnt"]
        })
    );
    let change = |from: &str, to: &str| {
        json!({
            "event": "block.changed", "level": "minecraft:overworld", "pos": [1, -2, 3],
            "from": {"id": from, "properties": {}}, "to": {"id": to, "properties": {"unstable": "false"}}
        })
    };
    game.send(change("minecraft:air", "minecraft:tnt"));
    game.send(change("gems:ore", "minecraft:air"));
    assert_eq!(
        game.log(),
        ["first minecraft:tnt[unstable=false]", "second gems:ore at BlockPos { x: 1, y: -2, z: 3 }"]
    );
}

#[test]
#[should_panic(expected = "the mod can't start: storage.get: its reply has another form than expected")]
fn a_start_that_fails_stops_the_mod() {
    fn start(_: &mut Handlers) -> Result {
        storage::get::<u32>("count").map(drop)
    }
    let mut game = Game::new();
    game.store("count", "many");
    game.start_server(start);
}

#[test]
#[should_panic(expected = "the mod can't start: events.subscribe: there is no event \\\"explosio\\\"")]
fn a_subscription_the_game_refuses_stops_the_mod() {
    fn start(on: &mut Handlers) -> Result {
        on.named("explosio", |_, _| {});
        Ok(())
    }
    let mut game = Game::new();
    game.reply("events.subscribe", |_| Err("there is no event \\\"explosio\\\"".into()));
    game.start_server(start);
}

#[test]
#[should_panic(expected = "this code has no client half; take \"client\" out of mod.json")]
fn code_that_runs_as_the_wrong_half_says_so() {
    let mut game = Game::new();
    game.reply("game.side", |_| Ok(json!("client")));
    game.start_server(nothing);
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Home {
    pos: BlockPos,
    level: Level,
    owner: Uuid,
}

#[test]
fn values_of_any_type_are_stored() {
    let game = Game::server(nothing);
    let home = Home { pos: BlockPos::new(1, 2, 3), level: Level::End, owner: ALEX.parse().unwrap() };
    assert_eq!(storage::get::<Home>("home"), Ok(None));
    storage::set("home", &home).unwrap();
    storage::set("hope", "text").unwrap();
    assert_eq!(game.stored("home"), Some(json!({"pos": [1, 2, 3], "level": "minecraft:the_end", "owner": ALEX})));
    assert_eq!(storage::get("home"), Ok(Some(home)));
    assert!(storage::get::<u32>("home").unwrap_err().to_string().starts_with("storage.get: its reply"));
    assert_eq!(storage::keys("ho"), Ok(vec!["home".into(), "hope".into()]));
    assert_eq!(storage::keys("hom"), Ok(vec!["home".into()]));
    assert_eq!((storage::delete("home"), storage::delete("home")), (Ok(true), Ok(false)));
}

#[test]
fn timers_carry_data_and_end() {
    fn start(on: &mut Handlers) -> Result {
        timer::after(2, Home { pos: BlockPos::default(), level: Level::Overworld, owner: Uuid(1) })?;
        let again = timer::every(3, ())?;
        on.event(move |_, e: Timer| -> Result {
            if e.id == again {
                info!("again at {}", e.tick);
                if e.tick == 6 {
                    assert_eq!((timer::cancel(again), timer::cancel(again)), (Ok(true), Ok(false)));
                }
            } else {
                info!("once at {} for {}", e.tick, e.read::<Home>()?.owner);
            }
            Ok(())
        });
        Ok(())
    }
    let mut game = Game::server(start);
    game.ticks(12);
    assert_eq!(game.log(), ["once at 2 for 00000000-0000-0000-0000-000000000001", "again at 3", "again at 6"]);
}

#[test]
fn halves_send_and_read_messages() {
    fn client(on: &mut Handlers) -> Result {
        on.event(|_, e: Message| -> Result {
            let words: Vec<String> = e.read()?;
            net::send_to_server("hall:count", &words.len()).map(drop)
        });
        Ok(())
    }
    let mut game = Game::client(client);
    let message = |data| json!({"event": "message", "player": ALEX, "channel": "hall:words", "data": data});
    game.send(message(json!(["a", "b"])));
    assert_eq!(game.take_sent(), [json!({"channel": "hall:count", "data": 2})]);
    game.send(message(json!({"a": 1})));
    assert!(game.take_sent().is_empty() && game.trouble()[0].starts_with("message: "));
    assert!(storage::get::<u32>("x").is_err(), "client code has no storage");

    let alex: Uuid = ALEX.parse().unwrap();
    assert_eq!(net::send_to(alex, "hall:a", "x"), Ok(true));
    assert_eq!(net::send_to_each(&[alex, Uuid(2)], "hall:a", &()), Ok(2));
    assert_eq!(net::send_to_server_as(alex, "hall:a", &1), Ok(true));
    let sent = game.take_sent();
    assert_eq!(sent[0], json!({"channel": "hall:a", "data": "x", "to": ALEX}));
    assert_eq!(sent[1]["to"], json!([ALEX, "00000000-0000-0000-0000-000000000002"]));
    assert_eq!(sent[2], json!({"channel": "hall:a", "data": 1, "player": ALEX}));
    game.reply("net.send", |_| Ok(json!(0)));
    assert_eq!(net::send_to(alex, "hall:a", "x"), Ok(false));
}

#[test]
fn the_games_operations_read_and_write_its_forms() {
    let mut g = Game::server(nothing);
    g.reply("game.info", |_| {
        Ok(json!({
            "game": "1.13.0", "api": 1, "tick": 5, "world": "World", "seed": "18446744073709551615",
            "dedicated": true, "hardcore": false, "later": 1
        }))
    });
    g.reply("game.mods", |_| Ok(json!([{"id": "a_mod", "name": "A Mod", "version": "1.0.0"}])));
    g.reply("game.rule", |a| Ok(if a["name"] == "random_tick_speed" { json!(3) } else { json!(true) }));
    g.reply("game.set_rule", |_| Ok(json!(null)));
    g.reply("game.weather", |_| Ok(json!("thunder")));
    g.reply("game.set_weather", |_| Ok(json!(null)));
    g.reply("game.set_time", |a| if a["time"] == 24_000 { Err("too late".into()) } else { Ok(json!(null)) });
    g.reply("game.difficulty", |_| Ok(json!("hard")));
    let about = game::info().unwrap();
    assert_eq!((about.seed, about.dedicated, about.world.as_str()), (u64::MAX, true, "World"));
    assert_eq!(game::mods().unwrap()[0].id, "a_mod");
    assert_eq!((game::rule("random_tick_speed"), game::rule("pvp")), (Ok(Rule::Int(3)), Ok(Rule::Bool(true))));
    assert_eq!((game::weather(), game::difficulty()), (Ok(Weather::Thunder), Ok(game::Difficulty::Hard)));
    g.take_calls();
    game::set_rule("random_tick_speed", 5).unwrap();
    game::set_rule("pvp", false).unwrap();
    game::set_weather(Weather::Rain, 20).unwrap();
    game::set_weather(Weather::Clear, None).unwrap();
    game::set_time(6_000).unwrap();
    assert_eq!(game::set_time(24_000).unwrap_err().to_string(), "game.set_time: too late");
    assert_eq!(
        g.take_calls()[..5],
        [
            json!({"op": "game.set_rule", "name": "random_tick_speed", "value": 5}),
            json!({"op": "game.set_rule", "name": "pvp", "value": false}),
            json!({"op": "game.set_weather", "weather": "rain", "ticks": 20}),
            json!({"op": "game.set_weather", "weather": "clear", "ticks": null}),
            json!({"op": "game.set_time", "time": 6000}),
        ]
    );
}

#[test]
fn blocks_by_number() {
    let mut game = Game::server(nothing);
    let (here, there) = (BlockPos::new(1, 2, 3), BlockPos::new(9, 9, 9));
    game.put_block(Level::Nether, here, State(5));
    assert_eq!(block_get(Level::Nether, here), Some(State(5)));
    assert_eq!((block_get(Level::Nether, there), block_get(Level::Overworld, here)), (None, None));
    assert_eq!(block_set(Level::Nether, here, State(5)), Some(false));
    assert_eq!(block_set(Level::Nether, here, State(6)), Some(true));
    assert_eq!(block_set(Level::Nether, there, State(6)), None);
    assert_eq!(block_get(Level::Nether, here), Some(State(6)));
}

#[test]
fn random_numbers_stay_in_their_range() {
    let _game = Game::server(nothing);
    let mut seen = [false; 6];
    for _ in 0..1_000 {
        seen[voxelcraft_mod::random_below(6) as usize] = true;
        assert!((0.0..1.0).contains(&voxelcraft_mod::random_float()));
    }
    assert_eq!(seen, [true; 6]);
    assert_eq!(voxelcraft_mod::random_below(0), 0);
    assert!(voxelcraft_mod::chance(1.0) && !voxelcraft_mod::chance(0.0));
}

#[test]
fn forms_read_what_the_game_writes() {
    let read = |v| serde_json::from_value::<Item>(v).unwrap();
    let sword = json!({"id": "minecraft:diamond_sword", "count": 1, "components": {"minecraft:damage": 5}});
    assert_eq!(read(sword.clone()), Item::new("minecraft:diamond_sword").with("minecraft:damage", 5));
    assert_eq!(json!(read(sword.clone())), sword);
    assert_eq!(serde_json::from_value::<Option<Item>>(json!(null)).unwrap(), None);
    let furnace = json!({"id": "minecraft:furnace", "properties": {"facing": "north", "lit": "true"}});
    let block: Block = serde_json::from_value(furnace.clone()).unwrap();
    assert_eq!((block.get("lit"), block.get("half")), (Some("true"), None));
    assert_eq!(block.to_string(), "minecraft:furnace[facing=north,lit=true]");
    assert_eq!(json!(Block::from(block.to_string().as_str())), furnace);
    assert_eq!(Block::from("minecraft:stone").to_string(), "minecraft:stone");
    for bad in ["", "0f1e2d3c", "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1fg", "0f1e2d3c4-b5a-6978-8796-a5b4c3d2e1f0"] {
        assert!(bad.parse::<Uuid>().is_err(), "{bad}");
    }
    assert_eq!(ALEX.to_uppercase().parse::<Uuid>(), ALEX.parse());
    for (i, level) in Level::ALL.into_iter().enumerate() {
        assert_eq!((json!(level), level as usize), (json!(level.id()), i));
    }
}

#[test]
fn a_world_that_opens_again_has_the_storage_and_no_timers() {
    fn start(on: &mut Handlers<u32>) -> Result<u32> {
        on.event(|n, _: Tick| {
            *n += 1;
            storage::set("n", n)
        });
        Ok(storage::get("n")?.unwrap_or(0))
    }
    let mut game = Game::server(start);
    game.ticks(2);
    game.start_server(start);
    game.ticks(1);
    assert_eq!(game.stored("n"), Some(json!(3)));
}
