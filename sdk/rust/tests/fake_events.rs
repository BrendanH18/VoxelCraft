//! The events against the fake game. `events.jsonl` has what a mod reads: one
//! event of each form the game sent while its own tests ran, written down
//! where `src/mods/events.rs` makes the text. The other events here are the
//! examples of `docs/mods.md`.

use std::collections::{BTreeMap, BTreeSet};

use voxelcraft_mod::event::*;
use voxelcraft_mod::testing::Game;
use voxelcraft_mod::{
    Answer, BlockPos, Face, Hand, Handlers, Item, Level, Result, State, Uuid, Value, Vec3, block_get, block_set, info,
    json,
};

/// Every type there is, by what it can be given to.
macro_rules! every_event {
    (after: $($after:ident)*; before: $($before:ident)*;) => {
        /// Hears everything and writes it to the log. It refuses whatever can
        /// be refused.
        fn hear_all(on: &mut Handlers) -> Result {
            $(on.event(|_, e: $after| info!("{e:?}"));)*
            $(
                on.event(|_, e: $before| info!("{e:?}"));
                on.before(|_, e: &$before| {
                    info!("{e:?}");
                    Answer::Cancel
                });
            )*
            on.block_changed(["minecraft:stone"], |_, e: BlockChanged| info!("{e:?}"));
            Ok(())
        }

        const AFTER: &[&str] = &[$($after::NAME,)* BlockChanged::NAME];
        const BEFORE: &[&str] = &[$($before::NAME,)*];
    };
}

every_event! {
    after: ServerStart ServerStop WorldSave Tick LevelTick Timer PlayerJoin PlayerLeave PlayerRespawn
        PlayerChangedLevel PlayerDied BlockRandomTick BlockNeighbour ItemCrafted EntitySpawned EntityRemoved
        EntityDied ProjectileHit Message;
    before: Chat CommandTyped PlayerAttack BlockBroken BlockPlaced BlockUsed ItemUsed ItemDropped ItemPickedUp
        EntityUsed EntityHurt Explosion;
}

/// Events that belong to a command, a menu, a dialog or a key.
const OTHERS: [&str; 6] =
    ["command.called", "dialog.answered", "menu.clicked", "menu.closed", "key.pressed", "key.released"];

/// What the game sent.
fn sent() -> Vec<Value> {
    let lines = include_str!("events.jsonl").lines();
    lines.map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The table of events: the name, whether there is a before event, and what
/// the row says about the fields.
fn table() -> BTreeMap<&'static str, (bool, &'static str)> {
    let (_, text) = include_str!("../../../docs/mods.md").split_once("| Event | Before | Fields").unwrap();
    let rows = text.lines().skip(2).take_while(|line| line.starts_with('|'));
    let cells = rows.map(|row| row.splitn(4, '|').collect::<Vec<_>>());
    cells
        .flat_map(|c| c[1].split('`').skip(1).step_by(2).map(move |name| (name, (c[2].contains("yes"), c[3]))))
        .collect()
}

/// The first example of an event in `docs/mods.md`.
fn example(name: &str) -> Value {
    let text = include_str!("../../../docs/mods.md");
    let start = text.find(&format!("{{\"event\": \"{name}\"")).unwrap_or_else(|| panic!("no example of {name}"));
    serde_json::Deserializer::from_str(&text[start..]).into_iter().next().unwrap().unwrap()
}

/// What a handler for this type gets.
fn read<T: EventType>(event: Value) -> T {
    assert_eq!(event["event"].as_str().unwrap().trim_start_matches("before."), T::NAME);
    serde_json::from_value(event).unwrap()
}

fn id(text: &str) -> Uuid {
    text.parse().unwrap()
}

const STEVE: &str = "5627dd98-e6be-3c21-b8a8-e92344183641";

#[test]
fn the_types_are_those_of_the_reference() {
    let table = table();
    let ours = || AFTER.iter().chain(BEFORE).copied();
    let there: BTreeSet<&str> = table.keys().copied().filter(|name| !OTHERS.contains(name)).collect();
    assert_eq!(there, ours().collect());
    assert_eq!(there.len(), ours().count(), "none is listed twice");
    let refusable: BTreeSet<&str> = table.iter().filter(|(_, (before, _))| *before).map(|(name, _)| *name).collect();
    assert_eq!(refusable, BEFORE.iter().copied().collect());
}

/// Each field the game sends is in the type and in the reference, and what is
/// null is `None`.
#[test]
fn a_handler_gets_all_that_the_game_sends() {
    let (mut game, table) = (Game::server(hear_all), table());
    let mut heard = BTreeSet::new();
    for event in sent() {
        let name = event["event"].as_str().unwrap();
        let after = name.trim_start_matches("before.");
        let before = game.log().len();
        let answer = game.send(event.clone());
        assert_eq!(answer, if name == after { Answer::Allow } else { Answer::Cancel }, "{event}");
        let log = game.log();
        assert_eq!(log.len(), before + 1, "{event}\n{:?}", &log[before..]);
        let line = log.last().unwrap();
        for (field, value) in event.as_object().unwrap().iter().filter(|(field, _)| *field != "event") {
            let ours = if field == "type" { "kind" } else { field };
            assert!(line.contains(&format!(" {ours}: ")), "{line}\nhas no {field}: {event}");
            let none = line.contains(&format!(" {ours}: None"));
            assert_eq!(none, value.is_null() && field != "data", "{field} of {line}\n{event}");
            assert!(field == "tick" || table[after].1.contains(&format!("`{field}`")), "{field} of {name}");
        }
        heard.insert(name.to_owned());
    }
    assert!(game.trouble().is_empty(), "{:?}", game.trouble());
    // The game sent each of them, before and after.
    let before = BEFORE.iter().map(|name| format!("before.{name}"));
    let all: BTreeSet<String> = AFTER.iter().chain(BEFORE).map(|name| name.to_string()).chain(before).collect();
    assert_eq!(all.difference(&heard).collect::<Vec<_>>(), [""; 0]);
}

/// Which fields may be null, as in the game's code, and no others.
#[test]
fn what_may_be_missing_is_an_option() {
    let optional = [
        ("block.broken", "tool"),
        ("block.used", "item"),
        ("command", "player"),
        ("entity.died", "killer"),
        ("entity.hurt", "attacker"),
        ("entity.used", "item"),
        ("explosion", "source"),
        ("item.used", "on"),
        ("player.attack", "entity"),
        ("player.attack", "item"),
        ("player.died", "killer"),
        ("projectile.hit", "block"),
        ("projectile.hit", "block_pos"),
        ("projectile.hit", "entity"),
        ("projectile.hit", "owner"),
        ("projectile.hit", "projectile"),
    ];
    let mut found = BTreeSet::new();
    for event in sent() {
        let name = event["event"].as_str().unwrap().trim_start_matches("before.").to_owned();
        for field in event.as_object().unwrap().keys().filter(|f| !["event", "data"].contains(&&***f)) {
            let mut event = event.clone();
            event["event"] = name.clone().into();
            event[field] = Value::Null;
            if Event::read(event.to_string().as_bytes()).is_ok() {
                found.insert((name.clone(), field.clone()));
            }
        }
    }
    assert_eq!(found, optional.map(|(name, field)| (name.into(), field.into())).into());
}

#[test]
fn the_examples_of_the_reference_are_read() {
    let e: PlayerChangedLevel = read(example("player.changed_level"));
    assert_eq!((e.tick, e.player, &*e.name), (812, id(STEVE), "Steve"));
    assert_eq!((e.from, e.to, e.level), (Level::Overworld, Level::Nether, Level::Nether));
    assert_eq!(e.pos, Vec3::new(8.5, 71.0, 8.5));

    let e: BlockUsed = read(example("before.block.used"));
    assert_eq!((e.pos, e.block, e.face), (BlockPos::new(10, 63, -4), "minecraft:stone".into(), Face::Up));
    assert_eq!(e.item, Some(Item::new("minecraft:oak_planks").count(5)));
    assert_eq!((e.hand, e.sneaking), (Hand::Main, false));

    let e: ItemUsed = read(example("item.used"));
    assert_eq!((e.item, e.on, e.acted), (Item::new("minecraft:snowball").count(3), None, true));

    let e: EntityHurt = read(example("entity.hurt"));
    assert_eq!((&*e.kind, &*e.cause, e.amount, e.dealt), ("minecraft:cow", "minecraft:player_attack", 7.0, 7.0));
    assert_eq!(e.attacker, Some(id(STEVE)));
    assert!(!e.is_player());

    let e: ProjectileHit = read(example("projectile.hit"));
    assert_eq!((&*e.kind, e.owner), ("minecraft:arrow", Some(id(STEVE))));
    assert_eq!(e.block, Some("minecraft:oak_log[axis=y]".into()));
    assert_eq!((e.block_pos, e.entity), (Some(BlockPos::new(12, 65, 3)), None));

    let e: Explosion = read(example("before.explosion"));
    assert_eq!((e.power, e.kind, &*e.cause), (4.0, ExplosionKind::Tnt, "minecraft:player_explosion"));
    assert_eq!(e.source, Some(id(STEVE)));
    assert_eq!((e.blocks, e.block_count), (vec![BlockPos::new(0, 63, 0), BlockPos::new(1, 63, 0)], 2));
}

/// Two fields exist only once it has happened.
#[test]
fn before_it_happens_nothing_was_dealt_or_done() {
    let without = |name: &str, field: &str| {
        let mut event = example(name);
        event["event"] = format!("before.{name}").into();
        event.as_object_mut().unwrap().remove(field).unwrap();
        event
    };
    let e: EntityHurt = read(without("entity.hurt", "dealt"));
    assert_eq!((e.amount, e.dealt), (7.0, 0.0));
    let e: ItemUsed = read(without("item.used", "acted"));
    assert!(!e.acted);
}

/// A mod that only wants to know isn't asked, and one that allows it lets it
/// happen.
#[test]
fn a_mod_hears_what_it_named() {
    fn start(on: &mut Handlers) -> Result {
        on.event(|_, e: EntityHurt| info!("after {}", e.dealt));
        on.before(|_, e: &BlockUsed| if e.sneaking { Answer::Cancel } else { Answer::Allow });
        Ok(())
    }
    let mut game = Game::server(start);
    let mut hurt = example("entity.hurt");
    game.send(hurt.clone());
    hurt["event"] = "before.entity.hurt".into();
    assert_eq!(game.send(hurt), Answer::Allow);
    let mut click = example("before.block.used");
    assert_eq!(game.send(click.clone()), Answer::Allow);
    click["sneaking"] = json!(true);
    assert_eq!(game.send(click), Answer::Cancel);
    assert_eq!(game.log(), ["after 7"]);
}

/// A level a data pack or a player made (`docs/custom-dimensions.md`).
#[test]
fn a_custom_level_is_a_level_like_any_other() {
    const ROOMS: &str = "workshop:rooms/blue_floor";
    const ALEX: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
    fn guard(on: &mut Handlers) -> Result {
        on.before(|_, _: &BlockBroken| Answer::Cancel);
        on.event(|_, e: PlayerJoin| info!("{} joined {}", e.name, e.level));
        Ok(())
    }
    let mut game = Game::server(guard);
    let dirt = json!({"id": "minecraft:dirt", "properties": {}});
    let answer = game.send(json!({"event": "before.block.broken", "tick": 17, "block": dirt, "level": ROOMS,
        "player": ALEX, "pos": [3, 200, 10], "tool": null}));
    assert_eq!(answer, Answer::Cancel);
    game.send(json!({"event": "player.join", "player": ALEX, "name": "Alex", "level": ROOMS, "pos": [1.5, 64, -3.25]}));
    assert_eq!(game.log(), [format!("Alex joined {ROOMS}")]);

    let rooms: Level = ROOMS.parse().unwrap();
    assert_eq!((rooms.id(), json!(rooms)), (ROOMS, json!(ROOMS)));
    assert_eq!(serde_json::from_value::<Level>(json!(ROOMS)).unwrap(), rooms);
    assert_eq!("minecraft:the_end".parse::<Level>().unwrap(), Level::End);
    assert!("nowhere".parse::<Level>().is_err());

    let (here, other) = (BlockPos::new(1, 2, 3), "workshop:attic".parse::<Level>().unwrap());
    game.put_block(rooms, here, State(5));
    assert_eq!(block_set(rooms, here, State(6)), Some(true));
    assert_eq!((block_get(rooms, here), block_get(other, here)), (Some(State(6)), None));
    assert_eq!(block_get(Level::Overworld, here), None);
}
