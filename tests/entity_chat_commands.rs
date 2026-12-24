//! v1.7 Track 6: `/attribute`, `/ride`, `/spectate`, the chat commands,
//! `/tellraw`, `/stopsound`, `/stopwatch` and `/execute if
//! items|slots|stopwatch`, run in a headless game. See
//! `docs/verification/2026-12-07-v1.7-track-6-entity-chat-commands.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::riding::Camera;
use voxelcraft::commands::stopwatch::Stopwatches;
use voxelcraft::commands::{Known, LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::entity::attributes::Attributes;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo", in an empty sky, with the world's
/// scoreboard and stopwatches and a clock the test turns.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    board: Scoreboard,
    stopwatches: Stopwatches,
    clock: i64,
    level: PermissionLevel,
    outputs: Vec<Output>,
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
            stopwatches: Stopwatches::default(),
            clock: 1_000,
            level: PermissionLevel::Owners,
            outputs: Vec::new(),
        }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players.collect(), Dimension::Overworld, levels, &self.rules, 7);
        server.scoreboard = Some(&mut self.board);
        server.stopwatches = Some(&mut self.stopwatches);
        server.stopwatch_clock = Some(self.clock);
        let reply = server.run(0, self.level, line);
        self.outputs = std::mem::take(&mut server.outputs);
        reply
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

    fn ada(&self) -> &PlayerSession {
        &self.players[0].1
    }

    fn mob(&self, kind: MobKind) -> &voxelcraft::entity::Mob {
        self.entities.mobs.iter().find(|m| m.kind == kind).expect("the mob")
    }

    fn chat(&self) -> Vec<(PlayerId, String)> {
        self.outputs.iter().filter_map(|o| o.chat().map(|(id, line)| (id, line.into_owned()))).collect()
    }

    /// v1.8 Track 5: every chat line with its styles: for whom (none for
    /// everyone), and the text.
    fn texts(&self) -> Vec<(Option<PlayerId>, voxelcraft::text::Text)> {
        self.outputs
            .iter()
            .filter_map(|o| match o {
                Output::Chat(id, line) => Some((Some(*id), line.as_str().into())),
                Output::ChatText(id, text) => Some((Some(*id), text.clone())),
                Output::Broadcast(line) => Some((None, line.as_str().into())),
                Output::BroadcastText(text) => Some((None, text.clone())),
                _ => None,
            })
            .collect()
    }

    /// v1.8 Track 5: the broadcast lines' words, styled or not.
    fn said(&self) -> Vec<String> {
        self.outputs.iter().filter_map(|o| o.broadcast().map(std::borrow::Cow::into_owned)).collect()
    }
}

const BO: PlayerId = PlayerId(1);

/// `AttributeCommand`: values, base values and modifiers on a player, with
/// Java's messages, and the body reading them back.
#[test]
fn attribute_reads_and_changes_a_players_attributes() {
    let mut g = Game::new();
    let get = "attribute @s minecraft:max_health get";
    assert_eq!(g.ok(get), "The value of attribute Max Health for entity Ada is 20.0");
    assert_eq!(
        g.ok("attribute @s max_health base set 40"),
        "The base value for attribute Max Health for entity Ada set to 40.0"
    );
    assert_eq!(g.ada().vitals.max_health(), 40.0);
    assert_eq!(
        g.ok("attribute @s max_health base get"),
        "The base value of attribute Max Health for entity Ada is 40.0"
    );
    assert_eq!(
        g.ok("attribute @s max_health modifier add test:boost 0.5 add_multiplied_base"),
        "Added modifier test:boost to attribute Max Health for entity Ada"
    );
    assert_eq!(g.ok(get), "The value of attribute Max Health for entity Ada is 60.0");
    assert_eq!(
        g.err("attribute @s max_health modifier add test:boost 1 add_value"),
        "Modifier test:boost is already present on attribute Max Health for entity Ada"
    );
    assert_eq!(
        g.ok("attribute @s max_health modifier value get test:boost"),
        "The value of modifier test:boost on attribute Max Health for entity Ada is 0.5"
    );

    // Saved with the player and read back; a respawn keeps the base value
    // and drops the modifier (`ServerPlayer.restoreFrom`).
    let saved = g.ada().vitals.attributes.serialize();
    let back = Attributes::deserialize(&saved);
    assert_eq!(back.serialize(), saved);
    let mut vitals = g.ada().vitals.clone();
    vitals.respawn();
    assert_eq!(vitals.max_health(), 40.0);
    assert_eq!(vitals.health, 40.0);

    assert_eq!(
        g.ok("attribute @s max_health modifier remove test:boost"),
        "Removed modifier test:boost from attribute Max Health for entity Ada"
    );
    assert_eq!(
        g.err("attribute @s max_health modifier remove test:boost"),
        "Attribute Max Health for entity Ada has no modifier test:boost"
    );
    assert_eq!(
        g.ok("attribute @s max_health base reset"),
        "The base value for attribute Max Health for entity Ada reset to default 20.0"
    );
    assert!(g.ada().vitals.attributes.is_empty());

    // Speed: the player's own base (0.1 as a float) and the body's speed.
    assert_eq!(
        g.ok("attribute @s movement_speed base get"),
        "The base value of attribute Speed for entity Ada is 0.10000000149011612"
    );
    let walk = g.ada().player.movement_speed();
    g.ok("attribute @s movement_speed base set 0.2");
    assert!((g.ada().player.movement_speed() / walk - 2.0).abs() < 1e-4);

    assert_eq!(
        g.err("attribute @s minecraft:nope get"),
        "Can't find element 'minecraft:nope' of type 'minecraft:attribute'"
    );
}

/// `/attribute` on a mob: its maximum health follows, and the change is
/// saved with the level.
#[test]
fn attribute_changes_a_mob_and_its_save() {
    let mut g = Game::new();
    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b}");
    let zombie = "@e[type=zombie,limit=1]";
    assert_eq!(
        g.ok(&format!("attribute {zombie} max_health get")),
        "The value of attribute Max Health for entity Zombie is 20.0"
    );
    g.ok(&format!("attribute {zombie} max_health base set 50"));
    assert_eq!(g.mob(MobKind::Zombie).max_health(), 50.0);
    g.ok(&format!("attribute {zombie} armor modifier add test:plate 4 add_value"));
    // A zombie's armour base is 2 (`Zombie.createAttributes`).
    assert_eq!(g.ok(&format!("attribute {zombie} armor get")), "The value of attribute Armor for entity Zombie is 6.0");

    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let mut reloaded = Entities::new(1);
    reloaded.load_props(&props);
    let zombie = reloaded.mobs.iter().find(|m| m.kind == MobKind::Zombie).expect("the zombie");
    assert_eq!(zombie.max_health(), 50.0);
    let attributes = zombie.attributes.as_deref().expect("attributes");
    assert_eq!(attributes.modifier("armor", "test:plate").map(|m| m.amount), Some(4.0));
}

/// `RideCommand`: a mob boards another and leaves it; a player boards a
/// horse; Java's refusals.
#[test]
fn ride_mounts_and_dismounts() {
    let mut g = Game::new();
    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b}");
    g.ok("summon pig 4.5 150 12.5 {NoAI:1b}");
    let (zombie, pig) = ("@e[type=zombie,limit=1]", "@e[type=pig,limit=1]");
    assert_eq!(g.err(&format!("ride {zombie} dismount")), "Zombie is not riding any vehicle");
    assert_eq!(g.err(&format!("ride {zombie} mount @s")), "Players can't be ridden");
    assert_eq!(
        g.err(&format!("ride {zombie} mount {zombie}")),
        "Can't mount entity on itself or any of its passengers"
    );
    assert_eq!(g.ok(&format!("ride {zombie} mount {pig}")), "Zombie started riding Pig");
    assert!(g.mob(MobKind::Zombie).riding.is_some());
    assert_eq!(g.err(&format!("ride {zombie} mount {pig}")), "Zombie is already riding Pig");
    assert_eq!(g.err(&format!("ride {pig} mount {zombie}")), "Can't mount entity on itself or any of its passengers");
    assert_eq!(g.ok(&format!("ride {zombie} dismount")), "Zombie stopped riding Pig");
    assert!(g.mob(MobKind::Zombie).riding.is_none());

    g.ok("summon horse 12.5 150 8.5 {NoAI:1b}");
    assert_eq!(g.ok("ride @s mount @e[type=horse,limit=1]"), "Ada started riding Horse");
    assert!(g.ada().player.vehicle.is_some());
    assert_eq!(g.ok("ride @s dismount"), "Ada stopped riding Horse");
    assert!(g.ada().player.vehicle.is_none());
}

/// `SpectateCommand`: a spectator's camera follows an entity until it is
/// told to stop.
#[test]
fn spectate_follows_an_entity() {
    let mut g = Game::new();
    g.ok("summon pig 4.5 150 12.5 {NoAI:1b}");
    assert_eq!(g.err("spectate @e[type=pig,limit=1]"), "Ada is not in spectator mode");
    g.players[0].1.mode = GameMode::Spectator;
    assert_eq!(g.err("spectate @s"), "Cannot spectate yourself");
    assert_eq!(g.ok("spectate @e[type=pig,limit=1]"), "Now spectating Pig");
    assert!(matches!(g.ada().camera, Some(Camera::Entity(_))));
    let pig = g.mob(MobKind::Pig).pos;
    let (world, entities, session) = (&g.world, &g.entities, &mut g.players[0].1);
    session.follow_camera(world, entities, |_| None, false);
    assert_eq!(session.player.pos, pig);
    // Sneaking leaves the camera.
    session.follow_camera(world, entities, |_| None, true);
    assert!(session.camera.is_none());
    assert_eq!(g.err("spectate Ada Bo"), "Bo is not in spectator mode");
    g.players[1].1.mode = GameMode::Spectator;
    assert_eq!(g.ok("spectate Ada Bo"), "Now spectating Ada");
    assert_eq!(g.players[1].1.camera, Some(Camera::Player(PlayerId::HOST)));
    assert_eq!(g.err("spectate @r[name=Bo] Bo"), "Cannot spectate yourself");
}

/// `MsgCommand`, `EmoteCommands`, `TeamMsgCommand` and
/// `ListPlayersCommand`: Java's lines, to the players Java sends them to,
/// at level 0.
#[test]
fn chat_commands_reach_their_players() {
    let mut g = Game::new();
    g.level = PermissionLevel::All;
    g.ok("msg Bo hello there");
    assert_eq!(
        g.chat(),
        [(PlayerId::HOST, "You whisper to Bo: hello there".into()), (BO, "Ada whispers to you: hello there".into())]
    );
    g.ok("w @a hi");
    assert_eq!(g.chat().len(), 4, "to each, and the sender's copy of each");
    g.ok("me waves");
    assert_eq!(g.said(), ["* Ada waves"]);
    // Selectors stay text below level 2.
    g.ok("me sees @a");
    assert_eq!(g.said(), ["* Ada sees @a"]);
    g.level = PermissionLevel::Owners;
    g.ok("me sees @a");
    assert_eq!(g.said(), ["* Ada sees Ada, Bo"]);

    assert_eq!(g.err("teammsg hi"), "You must be on a team to message your team");
    g.ok("team add red");
    g.ok("team join red Ada");
    g.ok("team join red Bo");
    g.ok("tm hi team");
    assert_eq!(g.chat(), [(PlayerId::HOST, "-> [red] <Ada> hi team".into()), (BO, "[red] <Ada> hi team".into())]);

    assert_eq!(g.ok("list"), "There are 2 of a max of 8 players online: Ada, Bo");
    // `UUIDUtil.createOfflinePlayerUUID`.
    let uuids = g.ok("list uuids");
    assert!(uuids.starts_with("There are 2 of a max of 8 players online: Ada ("));
    assert_eq!(uuids.matches('-').count(), 8);

    let long = "x".repeat(257);
    assert_eq!(g.err(&format!("me {long}")), "Chat message was too long (257 > maximum 256 characters)");
    g.level = PermissionLevel::All;
    assert!(g.err("tellraw @s \"x\"").starts_with("Unknown or incomplete command"));
    assert!(g.err("stopsound @s").starts_with("Unknown or incomplete command"));
    assert_eq!(PermissionLevel::required("tellraw @a \"x\""), PermissionLevel::Gamemasters);
    assert_eq!(PermissionLevel::required("msg Bo hi"), PermissionLevel::All);
}

/// `TellRawCommand`: Java text components resolved for each player.
#[test]
fn tellraw_resolves_its_components() {
    let mut g = Game::new();
    g.ok(r#"tellraw @a {"text":"hi","color":"red","bold":true}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "hi".into()), (BO, "hi".into())]);
    g.ok(r#"tellraw @s ["a",{text:"b"},{text:"c",extra:["d"]}]"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "abcd".into())]);
    g.ok("scoreboard objectives add o dummy");
    g.ok("scoreboard players set Ada o 5");
    g.ok("scoreboard players set Bo o 7");
    // `*` is each reader.
    g.ok(r#"tellraw @a {score:{name:"*",objective:"o"}}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "5".into()), (BO, "7".into())]);
    g.ok(r#"tellraw @s {selector:"@a"}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "Ada, Bo".into())]);
    g.ok(r#"tellraw @s {selector:"@a",separator:" & "}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "Ada & Bo".into())]);
    g.ok(r#"tellraw @s {translate:"no.such.key",fallback:"%2$s then %1$s",with:["one",{text:"two"}]}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "two then one".into())]);
    g.ok(r#"tellraw @s {translate:"no.such.key"}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "no.such.key".into())]);
    g.ok(r#"tellraw @s {keybind:"key.jump"}"#);
    assert_eq!(g.chat(), [(PlayerId::HOST, "Space".into())]);
    assert!(g.err(r#"tellraw @s {nope:1}"#).starts_with("Invalid chat component"));
}

/// `StopSoundCommand`: what each player's audio stops, and Java's lines.
#[test]
fn stopsound_stops_each_targets_sounds() {
    let mut g = Game::new();
    assert_eq!(g.ok("stopsound @a"), "Stopped all sounds");
    assert_eq!(g.outputs, [Output::StopSound(PlayerId::HOST, None, None), Output::StopSound(BO, None, None)]);
    assert_eq!(g.ok("stopsound @s ambient"), "Stopped all 'ambient' sounds");
    assert_eq!(g.outputs, [Output::StopSound(PlayerId::HOST, Some(8), None)]);
    let pig = "minecraft:entity.pig.ambient";
    assert_eq!(g.ok(&format!("stopsound @s * {pig}")), format!("Stopped sound '{pig}'"));
    assert_eq!(g.outputs, [Output::StopSound(PlayerId::HOST, None, Some(pig.into()))]);
    assert_eq!(g.ok(&format!("stopsound Bo neutral {pig}")), format!("Stopped sound '{pig}' on source 'neutral'"));
    assert_eq!(g.outputs, [Output::StopSound(BO, Some(6), Some(pig.into()))]);
    assert!(g.err("stopsound @s *").starts_with("Unknown or incomplete command"));
}

/// `StopwatchCommand` and `execute if stopwatch`, on the test's clock.
#[test]
fn stopwatches_count_and_execute_tests_them() {
    let mut g = Game::new();
    assert_eq!(g.ok("stopwatch create race"), "Created stopwatch 'minecraft:race'");
    assert_eq!(g.err("stopwatch create minecraft:race"), "Stopwatch 'minecraft:race' already exists");
    g.clock += 2_500;
    assert_eq!(g.ok("stopwatch query race"), "Stopwatch 'minecraft:race' has run for 2.5s");
    g.ok("scoreboard objectives add o dummy");
    g.ok("execute store result score Ada o run stopwatch query race 1000");
    assert_eq!(g.board.score("Ada", "o").map(|s| s.value), Some(2_500));
    assert_eq!(g.ok("execute if stopwatch race 2..3"), "Test passed");
    assert_eq!(g.err("execute if stopwatch race 3.."), "Test failed");
    assert_eq!(g.ok("execute unless stopwatch race ..2"), "Test passed");
    assert_eq!(g.err("execute if stopwatch lap 0.."), "Stopwatch 'minecraft:lap' does not exist");

    // Saved at 2.5 s and loaded later: it goes on from 2.5 s.
    let saved = g.stopwatches.serialize_at(g.clock);
    g.stopwatches = Stopwatches::deserialize_at(&saved, 90_000);
    g.clock = 91_000;
    assert_eq!(g.ok("stopwatch query race"), "Stopwatch 'minecraft:race' has run for 3.5s");

    assert_eq!(g.ok("stopwatch restart race"), "Restarted stopwatch 'minecraft:race'");
    assert_eq!(g.ok("stopwatch query race"), "Stopwatch 'minecraft:race' has run for 0.0s");
    assert_eq!(g.ok("stopwatch remove race"), "Removed stopwatch 'minecraft:race'");
    assert_eq!(g.err("stopwatch remove race"), "Stopwatch 'minecraft:race' does not exist");
    assert!(g.stopwatches.is_empty());
}

/// `execute if items` counts matching items in the slots, `execute if
/// slots` the slots; 26.3 has no `execute if value`.
#[test]
fn execute_counts_items_and_slots() {
    let mut g = Game::new();
    g.ok("give @s dirt 5");
    g.ok("give @s stone 2");
    assert_eq!(g.ok("execute if items entity @s container.* minecraft:dirt"), "Test passed. Count: 5");
    assert_eq!(g.ok("execute if items entity @s container.* *"), "Test passed. Count: 7");
    assert_eq!(g.ok("execute if items entity @a container.* dirt"), "Test passed. Count: 5");
    assert_eq!(g.err("execute if items entity @s container.* diamond"), "Test failed");
    assert_eq!(g.ok("execute unless items entity @s weapon.offhand *"), "Test passed");
    assert_eq!(g.ok("execute if slots entity @s hotbar.*"), "Test passed. Count: 9");
    assert_eq!(g.err("execute unless slots entity @s hotbar.*"), "Test failed. Count: 9");
    assert!(!g.run("execute if value 1").errors.is_empty());
}

/// Completion offers the world's functions and stopwatches.
#[test]
fn completion_offers_loaded_functions_and_stopwatches() {
    let players = ["Ada".to_string()];
    let known = Known {
        functions: vec!["pack:start".into(), "minecraft:tick_all".into()],
        function_tags: vec!["minecraft:load".into()],
        stopwatches: vec!["minecraft:race".into()],
        dialogs: Vec::new(),
        generated_templates: ["demo:rooms/arch".into()].into(),
    };
    let complete = |line: &str| voxelcraft::commands::complete_with(line, &players, &known);
    assert_eq!(complete("/place template demo:r").as_deref(), Some("/place template demo:rooms/arch"));
    assert_eq!(
        complete("/execute as @s run place template demo:r").as_deref(),
        Some("/execute as @s run place template demo:rooms/arch")
    );
    assert_eq!(complete("/function pa").as_deref(), Some("/function pack:start"));
    assert_eq!(complete("/function #lo").as_deref(), Some("/function #load"));
    assert_eq!(complete("/stopwatch query r").as_deref(), Some("/stopwatch query race"));
    assert_eq!(complete("/execute if stopwatch r").as_deref(), Some("/execute if stopwatch race"));
    assert_eq!(complete("/attribute @s minecraft:max_h").as_deref(), Some("/attribute @s minecraft:max_health"));
}

/// v1.8 Track 5 (DEF-03): `/tellraw`, `/msg`, `/say` and `/teammsg` keep
/// Java's styles: a component's own, its parent's under it (an array's
/// later elements are the first's children), the whisper's grey italic,
/// a player's name with its hover, click and insertion, and the team
/// message's suggest style.
#[test]
fn chat_commands_keep_their_styles() {
    use voxelcraft::text::{AQUA, ClickEvent, GOLD, GRAY, HoverEvent, RED};
    let mut g = Game::new();
    g.ok(r#"tellraw @s [{"text":"Hi ","color":"gold","bold":true,"extra":[{"text":"there","italic":true}]},{"text":"click","click_event":{"action":"run_command","command":"/help"},"hover_event":{"action":"show_text","value":{"text":"tip","color":"red"}},"insertion":"ins"},{"keybind":"key.jump","color":"aqua"}]"#);
    let lines = g.texts();
    assert_eq!(lines.len(), 1);
    let (to, line) = &lines[0];
    assert_eq!(*to, Some(PlayerId::HOST));
    assert_eq!(line.as_str(), "Hi thereclickkey.jump", "the key bind waits for its reader's key");
    assert!(line.has_keybinds());
    let s = line.style_at(0);
    assert_eq!((s.color, s.bold, s.italic), (Some(GOLD), Some(true), None));
    let s = line.style_at(3);
    assert_eq!((s.color, s.bold, s.italic), (Some(GOLD), Some(true), Some(true)), "extra inherits");
    let s = line.style_at(8);
    assert_eq!((s.color, s.bold), (Some(GOLD), Some(true)), "an array's later elements inherit the first");
    assert_eq!(s.click.as_deref(), Some(&ClickEvent::RunCommand("/help".into())));
    assert_eq!(s.insertion.as_deref(), Some("ins"));
    let Some(HoverEvent::ShowText(tip)) = s.hover.as_deref() else { panic!("{s:?}") };
    assert_eq!((tip.as_str(), tip.style_at(0).color), ("tip", Some(RED)));
    assert_eq!(line.style_at(13).color, Some(AQUA));
    // The key bind shows the reader's key.
    let shown = line.with_keys(|k| if k == "key.jump" { "Space".into() } else { k.into() });
    assert_eq!(shown.as_str(), "Hi thereclickSpace");

    // `/msg`: grey and italic; the sender's name hovers, suggests a reply
    // and inserts itself.
    g.ok("msg Bo hi");
    let lines = g.texts();
    let (_, to_bo) = lines.iter().find(|(id, _)| *id == Some(BO)).unwrap();
    assert_eq!(to_bo.as_str(), "Ada whispers to you: hi");
    let s = to_bo.style_at(0);
    assert_eq!((s.color, s.italic), (Some(GRAY), Some(true)));
    assert_eq!(s.click.as_deref(), Some(&ClickEvent::SuggestCommand("/tell Ada ".into())));
    assert_eq!(s.insertion.as_deref(), Some("Ada"));
    assert!(matches!(s.hover.as_deref(), Some(HoverEvent::ShowEntity { kind, .. }) if kind == "minecraft:player"));
    assert!(to_bo.style_at(4).click.is_none(), "the words around the name don't click");

    // `/say`: `[Ada] hi` for everyone, the name styled the same way.
    g.ok("say hi");
    let lines = g.texts();
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].0, lines[0].1.as_str()), (None, "[Ada] hi"));
    assert_eq!(lines[0].1.style_at(1).insertion.as_deref(), Some("Ada"));
    assert!(lines[0].1.style_at(0).insertion.is_none());

    // `/teammsg`: the team's name in its colour, suggesting `/teammsg`.
    g.ok("team add red");
    g.ok("team modify red color red");
    g.ok("team join red Ada");
    g.ok("tm go");
    let lines = g.texts();
    let line = &lines[0].1;
    assert_eq!(line.as_str(), "-> [red] <Ada> go");
    let bracket = line.style_at(3);
    assert_eq!(bracket.color, Some(RED));
    assert_eq!(bracket.click.as_deref(), Some(&ClickEvent::SuggestCommand("/teammsg ".into())));
    let Some(HoverEvent::ShowText(hint)) = bracket.hover.as_deref() else { panic!() };
    assert_eq!(hint.as_str(), "Message Team");
    let Some(HoverEvent::ShowText(team)) = line.style_at(4).hover.as_deref() else { panic!() };
    assert_eq!(team.as_str(), "red", "the team's own name hovers over its display name");
    assert_eq!(line.style_at(10).color, Some(RED), "a member's name takes the team's colour");
}

/// v1.8 Track 5: a parse error's context line is styled as Java's
/// (`Commands.performCommand`), and failures are red.
#[test]
fn command_errors_are_red_with_javas_context_line() {
    use voxelcraft::text::{ClickEvent, GRAY, RED};
    let mut g = Game::new();
    let reply = g.run("attribute @s nonsense get");
    let texts = reply.error_texts();
    assert_eq!(texts.len(), 2, "{:?}", reply.errors);
    assert_eq!(texts[0].style_at(0).color, Some(RED));
    let context = &texts[1];
    assert!(context.ends_with("<--[HERE]"), "{context}");
    let at = context.find("nonsense").unwrap();
    let before = context.style_at(0);
    assert_eq!(before.color, Some(GRAY));
    assert_eq!(before.click.as_deref(), Some(&ClickEvent::SuggestCommand("/attribute @s nonsense get".into())));
    let wrong = context.style_at(at);
    assert_eq!((wrong.color, wrong.underlined), (Some(RED), Some(true)));
    let here = context.style_at(context.len() - 1);
    assert_eq!((here.color, here.italic), (Some(RED), Some(true)));
    // An error that isn't a parse error is red and nothing more.
    let reply = g.run("kill @e[type=minecraft:pig,limit=1]");
    for t in reply.error_texts() {
        assert_eq!(t.style_at(0).color, Some(RED));
    }
}
