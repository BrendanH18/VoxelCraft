//! v1.12 Track 6: text and command leftovers, run in a headless game:
//! styled lore, names, sign lines and book pages set by commands and kept
//! by saves; `/ride` onto mobs without a seat; Java's feedback colours and
//! operator broadcasts; `/particle`'s block state options; and `/tag` on
//! arrows, tridents, TNT, End crystals and the dragon. See
//! `docs/verification/2026-12-14-v1.12-track-6-text-commands.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::data::CommandStorage;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::particles::{BlockOption, Kind, Request};
use voxelcraft::rules::GameRules;
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::text::{AQUA, DARK_PURPLE, GOLD, GRAY, GREEN, RED, Text};
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);
const BO: PlayerId = PlayerId(1);

/// A host "Ada" and a guest "Bo", in an empty sky.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    board: Scoreboard,
    storage: CommandStorage,
    outputs: Vec<Output>,
    logged: Vec<Text>,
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
                ("Bo", PlayerSession::new(BO, FEET + DVec3::X * 4.0)),
            ],
            board: Scoreboard::default(),
            storage: CommandStorage::default(),
            outputs: Vec::new(),
            logged: Vec::new(),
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
        let reply = server.run(0, PermissionLevel::Owners, line);
        self.outputs = std::mem::take(&mut server.outputs);
        self.logged = std::mem::take(&mut server.logged);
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

    /// The styled lines for one player.
    fn told(&self, to: PlayerId) -> Vec<Text> {
        self.outputs
            .iter()
            .filter_map(|o| match o {
                Output::ChatText(id, text) if *id == to => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// The lines for the server's log.
    fn logged(&self) -> Vec<Text> {
        self.logged.clone()
    }
}

/// The style of the span reading exactly `words` in `text`.
#[track_caller]
fn style_exact(text: &Text, words: &str) -> voxelcraft::text::Style {
    text.spans().find(|s| s.text == words).unwrap_or_else(|| panic!("{words} in {text:?}")).style.clone()
}

/// The style of the first span reading `words` in `text`.
#[track_caller]
fn style_of(text: &Text, words: &str) -> voxelcraft::text::Style {
    text.spans().find(|s| s.text.contains(words)).unwrap_or_else(|| panic!("{words} in {text:?}")).style.clone()
}

/// Item 5 (DEF-03): `/tag` reaches arrows, tridents, primed TNT, End
/// crystals and the fight's dragon, and each keeps its tags in the save
/// that keeps its UUID.
#[test]
fn tags_reach_arrows_tridents_tnt_crystals_and_the_dragon() {
    use voxelcraft::entity::dragon::Fight;
    use voxelcraft::entity::trident::Throw;
    let mut g = Game::new();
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
    g.entities.throw_trident(Stack::new(voxelcraft::weapons::TRIDENT, 1), throw);
    g.entities.crystals.place(FEET + DVec3::Z * 3.0);
    let end = Generator::for_dimension(1, Dimension::End);
    g.entities.fight = Some(Fight::new(end.end().expect("the End")));
    let kinds = ["arrow", "tnt", "trident", "end_crystal", "ender_dragon"];
    for kind in kinds {
        g.ok(&format!("tag @e[type={kind}] add t_{kind}"));
        assert_eq!(g.ok(&format!("execute if entity @e[tag=t_{kind}]")), "Test passed. Count: 1", "{kind}");
        assert_eq!(g.ok(&format!("execute if entity @e[type={kind},tag=t_{kind}]")), "Test passed. Count: 1");
    }
    assert!(g.ok("tag @e[type=tnt] list").ends_with("has 1 tag(s): t_tnt"));
    g.ok("tag @e[type=arrow] add second");
    g.ok("tag @e[type=arrow] remove second");
    assert_eq!(g.err("tag @e[type=arrow] remove second"), "Target does not have this tag");

    // Saved with the level (and the fight's own record) and read back.
    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let fight = g.entities.fight.as_ref().unwrap().serialize(&g.entities.crystals);
    let mut back = Entities::new(1);
    back.load_props(&props);
    back.fight = Some(Fight::load(end.end().unwrap(), Some(&fight)));
    assert!(back.arrows[0].tags.has("t_arrow") && !back.arrows[0].tags.has("second"));
    assert!(back.tnt[0].tags.has("t_tnt"));
    assert!(back.tridents[0].tags.has("t_trident"));
    assert!(back.crystals.list[0].tags.has("t_end_crystal"));
    let dragon = back.fight.as_ref().and_then(|f| f.dragon.as_ref()).expect("the dragon");
    assert!(dragon.tags.has("t_ender_dragon"));
    // A fight saved before v1.12 (no `tags` section) loads its dragon untagged.
    let old = fight.split(';').filter(|s| !s.starts_with("tags ")).collect::<Vec<_>>().join(";");
    let old = Fight::load(end.end().unwrap(), Some(&old));
    assert!(old.dragon.as_ref().is_some_and(|d| d.tags.is_empty()));
}

/// Item 4: the block particle options read `block_state` as Java 26.4's
/// `BlockState.CODEC`: a block id, or `{id, properties}` keeping the
/// default for a property it can't read.
#[test]
fn particles_read_block_states() {
    let mut g = Game::new();
    g.ok("setblock 0 150 0 oak_log[axis=x]");
    let log_x = g.world.get_block(IVec3::new(0, 150, 0)).expect("loaded");
    g.ok("setblock 1 150 0 oak_log");
    let log = g.world.get_block(IVec3::new(1, 150, 0)).expect("loaded");
    assert_ne!(log, log_x);
    g.entities.particles.drain().for_each(drop);

    g.ok("particle block_marker{block_state:\"minecraft:glass\"} 8.5 151 8.5");
    g.ok("particle minecraft:dust_pillar{block_state:{id:\"oak_log\",properties:{axis:\"x\"}}} 8.5 151 8.5 0 0 0 0 3");
    g.ok("particle block_crumble{block_state:{id:oak_log,properties:{axis:\"q\",nope:\"1\"}}} 8.5 151 8.5");
    let made: Vec<Request> = g.entities.particles.drain().collect();
    let options: Vec<(BlockOption, Block)> = made
        .iter()
        .filter_map(|r| match r {
            Request::BlockOption { kind, block, .. } => Some((*kind, *block)),
            _ => None,
        })
        .collect();
    let glass = voxelcraft::java_registry::block("glass", "").expect("glass");
    assert_eq!(
        options,
        [
            (BlockOption::Marker, glass),
            (BlockOption::Pillar, log_x),
            (BlockOption::Pillar, log_x),
            (BlockOption::Pillar, log_x),
            (BlockOption::Crumble, log),
        ]
    );
    // The LAN carries them.
    let json = made[0].to_json().expect("sent to guests");
    assert!(matches!(
        Request::from_json(&json),
        Some(Request::BlockOption { kind: BlockOption::Marker, block, .. }) if block == glass
    ));

    // Falling dust in the block's dust colour (`FallingBlock.getDustColor`).
    g.ok("particle falling_dust{block_state:sand} 8.5 151 8.5");
    let dust: Vec<Request> = g.entities.particles.drain().collect();
    match dust.as_slice() {
        [Request::Burst(b)] => {
            assert_eq!(b.kind, Kind::FallingDust);
            let [r, gr, bl, _] = b.color.expect("coloured");
            assert_eq!(((r * 255.0).round(), (gr * 255.0).round(), (bl * 255.0).round()), (219.0, 211.0, 160.0));
        }
        other => panic!("{other:?}"),
    }
    // Water's render shape is invisible: no dust.
    g.ok("particle falling_dust{block_state:water} 8.5 151 8.5");
    assert_eq!(g.entities.particles.len(), 0);

    assert!(g.err("particle falling_dust{} 8.5 151 8.5").contains("Can't parse particle options: No key block_state"));
    assert!(g.err("particle block_marker{block_state:{properties:{}}} 8.5 151 8.5").contains("No key id in MapLike"));
}

/// Item 3: broadcast feedback reaches the other operators as
/// `[Name: message]` in grey italics and the server log (`Server::logged`); answers to the
/// caller alone (`sendSuccess(…, false)`) don't; `/give` names the item in
/// its rarity's colour and `/data get` colours its NBT.
#[test]
fn feedback_reaches_operators_in_java_styles() {
    let mut g = Game::new();
    g.players[1].1.operator = true;
    assert_eq!(g.ok("tag @s add seen"), "Added tag 'seen' to Ada");
    let told = g.told(BO);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].as_str(), "[Ada: Added tag 'seen' to Ada]");
    let style = style_of(&told[0], "Added");
    assert_eq!((style.color, style.italic), (Some(GRAY), Some(true)));
    assert_eq!(g.logged().iter().map(|t| t.as_str().to_string()).collect::<Vec<_>>(), [told[0].as_str()]);
    // The caller isn't told twice; a non-operator isn't told.
    assert!(g.told(PlayerId::HOST).is_empty());
    g.players[1].1.operator = false;
    g.ok("tag @s add again");
    assert!(g.told(BO).is_empty());
    g.players[1].1.operator = true;

    // Answers stay with the caller.
    assert_eq!(g.ok("tag @s list"), "Ada has 2 tag(s): again, seen");
    assert!(g.told(BO).is_empty() && g.logged().is_empty());
    assert_eq!(g.ok("execute if entity @s"), "Test passed. Count: 1");
    assert!(g.told(BO).is_empty());

    // `send_command_feedback` off: the operators aren't told; the log is.
    g.rules.set("send_command_feedback", "false").unwrap();
    g.run("tag @s add quiet");
    assert!(g.told(BO).is_empty());
    assert_eq!(g.logged().len(), 1);
    g.rules.set("send_command_feedback", "true").unwrap();
    g.rules.set("log_admin_commands", "false").unwrap();
    g.ok("tag @s add unlogged");
    assert!(g.logged().is_empty() && g.told(BO).len() == 1);

    // `/give`: the item's hover name in brackets in its rarity's colour.
    let reply = g.run("give @s minecraft:elytra");
    assert_eq!(reply.feedback, ["Gave 1 [Elytra] to Ada"]);
    let line = &reply.feedback_texts()[0];
    assert_eq!(style_of(line, "Elytra").color, Some(voxelcraft::text::LIGHT_PURPLE));
    assert_eq!(g.told(BO)[0].as_str(), "[Ada: Gave 1 [Elytra] to Ada]");

    // `/data get`: keys aqua, strings green, numbers gold, suffixes red.
    g.ok("data modify storage t x set value {a:1b,s:\"hi\"}");
    let reply = g.run("data get storage t x");
    let line = &reply.feedback_texts()[0];
    assert_eq!(line.as_str(), "Storage minecraft:t has the following contents: {a: 1b, s: \"hi\"}");
    assert_eq!(style_exact(line, "a").color, Some(AQUA));
    assert_eq!(style_exact(line, "1").color, Some(GOLD));
    assert_eq!(style_exact(line, "b").color, Some(RED));
    // The quotes stay plain (`TextComponentTagVisitor.visitString`).
    assert_eq!(style_exact(line, "hi").color, Some(GREEN));
    assert!(g.told(BO).is_empty(), "a query answers the caller alone");
}

#[test]
fn chat_nbt_preserves_pretty_syntax_with_or_without_highlighting() {
    let mut g = Game::new();
    g.ok(r#"data modify storage demo:story line set value {a:1b,s:"hi",arr:[B;7,-3]}"#);
    g.storage = CommandStorage::deserialize(&g.storage.serialize());
    let expected = r#"{arr: [B; 7b, -3b], a: 1b, s: "hi"}"#;
    g.ok(r#"tellraw @a {nbt:"line",storage:"demo:story",bold:true,color:"dark_purple"}"#);
    let line = &g.told(PlayerId::HOST)[0];
    assert_eq!(line.as_str(), expected);
    assert_eq!(g.told(BO), std::slice::from_ref(line));
    assert_eq!(g.outputs[0].chat().unwrap().1, expected);
    assert_eq!(voxelcraft::text::decode(&voxelcraft::text::encode(line)), *line);
    for (token, color) in
        [("{", DARK_PURPLE), ("arr", AQUA), ("B", RED), ("-3", GOLD), ("b", RED), ("\"", DARK_PURPLE), ("hi", GREEN)]
    {
        let style = line.style_at(line.find(token).unwrap());
        assert_eq!((style.color, style.bold), (Some(color), Some(true)), "{token}");
    }

    g.ok(r#"tellraw @s {nbt:"line",storage:"demo:story",plain:1b}"#);
    assert!(matches!(&g.outputs[..], [Output::Chat(PlayerId::HOST, line)] if line == expected));
    g.ok(r#"tellraw @s {nbt:"line.s",storage:"demo:story",plain:true,color:"red"}"#);
    assert_eq!(g.told(PlayerId::HOST), [Text::colored(r#""hi""#, RED)]);
    // NbtOps.getBooleanValue tests doubleValue(), including fractions and
    // integers whose low byte is zero. In plain mode every glyph inherits red.
    for flag in ["0.25d", "256"] {
        g.ok(&format!(r#"tellraw @s {{nbt:"line.s",storage:"demo:story",plain:{flag},color:"red"}}"#));
        assert_eq!(g.told(PlayerId::HOST), [Text::colored(r#""hi""#, RED)], "{flag}");
    }
    g.ok(r#"tellraw @s {nbt:"line.s",storage:"demo:story",plain:0d,color:"red"}"#);
    assert_eq!(style_exact(&g.told(PlayerId::HOST)[0], "hi").color, Some(GREEN));
    g.ok(r#"tellraw @s {nbt:"line.s",storage:"demo:story",interpret:true}"#);
    assert!(matches!(&g.outputs[..], [Output::Chat(PlayerId::HOST, line)] if line == "hi"));
    g.ok(r#"tellraw @s {nbt:"line.s",storage:"demo:story",plain:"invalid"}"#);
    assert_eq!(style_exact(&g.told(PlayerId::HOST)[0], "hi").color, Some(GREEN));
    let conflict = r#"tellraw @s {nbt:"line.s",storage:"demo:story",interpret:1b,plain:true}"#;
    assert!(g.err(conflict).contains("'interpret' and 'plain'"));
}

#[test]
fn chat_nbt_interpretation_counts_toward_the_component_depth_limit() {
    let mut g = Game::new();
    let cycle = r#"{nbt:"cycle",storage:"demo:story",interpret:true}"#;
    g.ok(&format!("data modify storage demo:story cycle set value {cycle}"));
    g.ok(&format!(r#"tellraw @s ["before", {cycle}, " after"]"#));
    assert_eq!(g.outputs[0].chat().unwrap().1, "before after");
}

#[test]
fn chat_nbt_resolves_each_match_and_keeps_separator_and_hover_styles() {
    use voxelcraft::text::HoverEvent;
    let mut g = Game::new();
    g.ok(r#"data modify storage demo:story words set value ["One","Two"]"#);
    g.ok(r#"tellraw @s {nbt:"words[]",storage:"demo:story",separator:{text:" / ",color:"red"},
          hover_event:{action:"show_text",value:{nbt:"XpLevel",entity:"@s"}}}"#);
    let line = &g.told(PlayerId::HOST)[0];
    assert_eq!(line.as_str(), r#""One" / "Two""#);
    assert_eq!(line.style_at(0).color, None);
    assert_eq!(style_exact(line, "One").color, Some(GREEN));
    assert_eq!(style_exact(line, " / ").color, Some(RED));
    assert_eq!(style_exact(line, "Two").color, Some(GREEN));
    let hover = HoverEvent::ShowText(Text::colored("0", GOLD));
    assert!(line.spans().all(|span| span.style.hover.as_deref() == Some(&hover)));
}

#[test]
fn locate_keeps_plain_feedback_and_answers_only_the_caller() {
    let mut g = Game::new();
    g.players[1].1.operator = true;
    let reply = g.run("execute store result storage t d int 1 run locate biome plains");
    assert!(reply.errors.is_empty(), "{reply:?}");
    let line = &reply.feedback_texts()[0];
    assert_eq!(reply.feedback, [line.as_str()]);
    assert_eq!(style_of(line, "[").color, Some(GREEN));
    assert!(g.told(BO).is_empty() && g.logged().is_empty());
    let distance = g.ok("data get storage t d");
    let distance = distance.split_whitespace().last().unwrap();
    assert!(line.ends_with(&format!(" ({distance} blocks away)")), "{line}");

    // No Nether biomes in the Overworld, so no coordinates to suggest.
    let failed = g.run("locate biome crimson_forest");
    assert!(failed.feedback.is_empty() && failed.styled.is_empty());
    assert!(failed.errors[0].starts_with("Could not find a biome"));
}

/// Item 1: lore and a styled name set by `/give`, in the tooltip's purple
/// italics, kept by the stack's save; the same name on a mob, by NBT.
#[test]
fn lore_and_styled_names_are_kept() {
    let mut g = Game::new();
    g.ok("give @s stick[custom_name={text:\"Wand\",bold:true},lore=[{text:\"Old\",color:\"red\"},\"plain\"]]");
    let stack = g.ada().inventory.get(0).expect("the stick");
    let name = stack.name.text().expect("named");
    assert_eq!((name.as_str(), style_of(&name, "Wand").bold), ("Wand", Some(true)));
    let lore = voxelcraft::inventory::extra::lore_lines(&stack);
    assert_eq!(lore.iter().map(|l| l.as_str()).collect::<Vec<_>>(), ["Old", "plain"]);
    let (old, plain) = (style_of(&lore[0], "Old"), style_of(&lore[1], "plain"));
    assert_eq!((old.color, old.italic), (Some(RED), Some(true)));
    assert_eq!((plain.color, plain.italic), (Some(DARK_PURPLE), Some(true)));
    // Saved and read back.
    let saved = voxelcraft::inventory::stack_to_string(Some(stack));
    let back = voxelcraft::inventory::stack_from_str(&saved).flatten().expect("loaded");
    assert_eq!(back, stack);
    assert_eq!(voxelcraft::inventory::extra::lore_lines(&back), lore);
    // `/data get` shows the components as Java writes them.
    let shown = g.ok("data get entity @s Inventory[0].components.\"minecraft:lore\"");
    assert!(
        shown.contains("color: \"red\"") && shown.contains("text: \"Old\"") && shown.contains("\"plain\""),
        "{shown}"
    );
    // Too many lines: Java's list limit.
    let many = vec!["\"x\""; 257].join(",");
    assert!(g.err(&format!("give @s stick[lore=[{many}]]")).contains("lore: list too long: 257 > 256"));

    // A mob named by NBT keeps the name's styles, through its save.
    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b,CustomName:{text:\"Bob\",color:\"gold\"}}");
    let name = g.mob(MobKind::Zombie).name.text().expect("named");
    assert_eq!(style_of(&name, "Bob").color, Some(GOLD));
    let shown = g.ok("data get entity @e[type=zombie,limit=1] CustomName");
    assert!(shown.contains("color: \"gold\"") && shown.contains("text: \"Bob\""), "{shown}");
    let saved = g.entities.nether_mobs_to_string();
    let mut back = Entities::new(2);
    back.load_nether_mobs(&saved);
    let zombie = back.mobs.iter().find(|m| m.kind == MobKind::Zombie).expect("saved");
    assert_eq!(zombie.name.text(), Some(name));
    // A name saved before v1.12 (no `name_text`) loads plain.
    let old = saved.replace("\"name_text\"", "\"ignored\"");
    let mut back = Entities::new(3);
    back.load_nether_mobs(&old);
    let zombie = back.mobs.iter().find(|m| m.kind == MobKind::Zombie).expect("saved");
    assert_eq!(zombie.name.text().map(|t| (t.as_str().to_string(), t.is_styled())), Some(("Bob".into(), false)));
}

/// Item 1: a sign's lines set as components by `/data` keep their styles
/// on both sides, through the level's save; plain lines save as before.
#[test]
fn sign_lines_keep_their_styles() {
    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    g.ok("setblock 10 150 10 oak_sign");
    g.ok(
        "data merge block 10 150 10 {front_text:{messages:[{text:\"Hi\",color:\"red\",bold:true},\"plain\",\"\",\"\"]},\
         back_text:{messages:[\"\",{text:\"Back\",italic:true},\"\",\"\"]}}",
    );
    let sign = g.world.wood_entities().sign(p).expect("the sign").clone();
    assert_eq!(sign.front.lines, ["Hi", "plain", "", ""]);
    let hi = sign.front.line_text(0);
    assert_eq!((style_of(&hi, "Hi").color, style_of(&hi, "Hi").bold), (Some(RED), Some(true)));
    assert!(!sign.front.line_text(1).is_styled());
    assert_eq!(style_of(&sign.back.line_text(1), "Back").italic, Some(true));
    // `/data get` writes the components back.
    let shown = g.ok("data get block 10 150 10 front_text.messages[0]");
    assert!(
        shown.contains("bold: 1b") && shown.contains("color: \"red\"") && shown.contains("text: \"Hi\""),
        "{shown}"
    );

    // Saved with the level and read back.
    let saved = g.world.wood_to_string();
    assert!(saved.contains("s:10,150,10="), "the plain entry stays: {saved}");
    let mut other = Game::new();
    other.world.set_block(p, g.world.get_block(p).expect("the sign"));
    other.world.load_wood(&saved);
    let back = other.world.wood_entities().sign(p).expect("loaded").clone();
    assert_eq!(back.front.line_text(0), hi);
    assert_eq!(back.back.line_text(1), sign.back.line_text(1));
    // A save from before v1.12 (no `st:` entry) loads its words.
    let old: Vec<&str> = saved.split('|').filter(|e| !e.starts_with("st:")).collect();
    let mut older = Game::new();
    older.world.set_block(p, g.world.get_block(p).expect("the sign"));
    older.world.load_wood(&old.join("|"));
    let back = older.world.wood_entities().sign(p).expect("loaded").clone();
    assert_eq!(back.front.lines, ["Hi", "plain", "", ""]);
    assert!(!back.front.line_text(0).is_styled());
}

/// Item 1: a written book's pages are components: styled pages keep their
/// styles through `/give`, `/data` and the stack's save; plain pages stay
/// plain text, as books saved before load.
#[test]
fn written_book_pages_are_components() {
    use voxelcraft::inventory::components::Payload;
    let mut g = Game::new();
    g.ok("give @s written_book[written_book_content={title:\"Tale\",author:\"Ada\",\
          pages:[{text:\"Red\",color:\"red\"},\"plain\",{raw:{text:\"Raw\",underlined:true}}]}]");
    let book = g.ada().inventory.get(0).expect("the book");
    let pages = match book.payload.map(|p| p.get()) {
        Some(Payload::WrittenBook(b)) => b.pages.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(pages[1], "plain");
    let red = voxelcraft::text::read_styled_line(&pages[0]).expect("styled");
    assert_eq!((red.as_str(), style_of(&red, "Red").color), ("Red", Some(RED)));
    let raw = voxelcraft::text::read_styled_line(&pages[2]).expect("styled");
    assert_eq!(style_of(&raw, "Raw").underlined, Some(true));
    // The book's reader gets the same pages.
    assert_eq!(voxelcraft::content::books::pages(&book), pages);
    // `/data get` writes them as `Filterable` components.
    let shown = g.ok("data get entity @s Inventory[0].components.\"minecraft:written_book_content\".pages[0]");
    assert!(
        shown.contains("{raw: {") && shown.contains("color: \"red\"") && shown.contains("text: \"Red\""),
        "{shown}"
    );
    // Saved and read back.
    let saved = voxelcraft::inventory::stack_to_string(Some(book));
    assert_eq!(voxelcraft::inventory::stack_from_str(&saved).flatten(), Some(book));
}

#[test]
fn a_forced_ride_survives_chunk_storage_and_disconnect_but_not_teleport() {
    let mut g = Game::new();
    g.ok("summon cow 4.5 150 12.5 {NoAI:1b}");
    g.ok("summon zombie 4.5 151 12.5 {NoAI:1b}");
    g.ok("ride @e[type=zombie,limit=1] mount @e[type=cow,limit=1]");
    g.ok("ride @s mount @e[type=zombie,limit=1]");
    let vehicle = g.ada().player.vehicle.unwrap();
    let root = g.mob(MobKind::Zombie).riding.unwrap();
    // Entirely unloaded terrain must not take the ride out from under a
    // player. Neither end of the chain has conventional mount seats.
    for mob in &mut g.entities.mobs {
        mob.pos.x += 32_000.0;
    }
    g.entities.sync_chunk_entities(&mut g.world);
    assert!(g.entities.mount(root).is_some() && g.entities.mount(vehicle).is_some());
    g.entities.park_vehicle(PlayerId::HOST, vehicle);
    assert!(g.entities.mount(root).is_none() && g.entities.mount(vehicle).is_none());
    let mut saved = std::collections::BTreeMap::new();
    g.entities.save_props(&mut saved);
    let mut back = Entities::new(2);
    back.load_props(&saved);
    assert_eq!(back.mount_for_player(PlayerId::HOST), Some(vehicle));
    assert_eq!(back.mount(vehicle).unwrap().riding, Some(root));
    assert_eq!(g.entities.resume_vehicle(PlayerId::HOST), Some(vehicle));
    g.ok("tp @s 2 150 3");
    assert_eq!(g.ada().player.vehicle, None);
    assert_eq!(g.entities.mount(vehicle).unwrap().player_passenger, None);
    assert_eq!(g.entities.mount(vehicle).unwrap().riding, Some(root));
    g.entities.sync_chunk_entities(&mut g.world);
    assert!(g.entities.mount(vehicle).is_none(), "the chunk can now take the vehicle");
}

/// Item 2: `/ride` seats a player on a mob without a seat and a mob on
/// any mob, at Java's passenger attachments; getting off puts the rider on
/// top; the ride is saved with the vehicle.
#[test]
fn ride_uses_passenger_attachments() {
    use voxelcraft::entity::mounts::MOB_VEHICLE;
    let mut g = Game::new();
    g.ok("summon cow 4.5 150 12.5 {NoAI:1b}");
    assert_eq!(g.ok("ride @s mount @e[type=cow,limit=1]"), "Ada started riding Cow");
    let cow = g.mob(MobKind::Cow);
    assert_eq!(cow.player_passenger, Some(PlayerId::HOST));
    let vehicle = g.ada().player.vehicle.expect("riding");
    assert_eq!(vehicle, MOB_VEHICLE | cow.uid);
    // `(0, 1.36875, 0)` less the player's 0.6.
    let seat = g.entities.mount_seat(vehicle, PlayerId::HOST).expect("a seat");
    assert!((seat - (cow.pos + DVec3::Y * (f64::from(1.36875f32) - 0.6))).length() < 1e-9, "{seat}");
    assert_eq!(g.ada().player.pos, seat);
    // One passenger: Bo can't board, nor can a mob.
    assert_eq!(g.err("ride Bo mount @e[type=cow,limit=1]"), "Bo couldn't start riding Cow");
    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b}");
    assert_eq!(g.err("ride @e[type=zombie,limit=1] mount @e[type=cow,limit=1]"), "Zombie couldn't start riding Cow");
    // Saved with the cow, by player ID.
    let saved = g.entities.nether_mobs_to_string();
    let mut back = Entities::new(2);
    back.load_nether_mobs(&saved);
    let cow_back = back.mobs.iter().find(|m| m.kind == MobKind::Cow).expect("saved");
    assert_eq!(cow_back.player_passenger, Some(PlayerId::HOST));
    assert_eq!(back.mount_for_player(PlayerId::HOST), Some(vehicle));
    // Off onto the middle of its top.
    assert_eq!(g.ok("ride @s dismount"), "Ada stopped riding Cow");
    let cow = g.mob(MobKind::Cow);
    assert_eq!(cow.player_passenger, None);
    assert_eq!(g.ada().player.pos, cow.pos + DVec3::Y * cow.shape().height);
    assert!(g.ada().player.vehicle.is_none());

    // A zombie on the cow: `(0, 1.36875, 0)` less its own 0.7.
    assert_eq!(g.ok("ride @e[type=zombie,limit=1] mount @e[type=cow,limit=1]"), "Zombie started riding Cow");
    let rides = |g: &Game| g.mob(MobKind::Zombie).riding;
    assert!(rides(&g).is_some());
    // The ride holds in the game's updates (it used to be dropped for a
    // vehicle that isn't a jockey mount).
    let ctx = voxelcraft::entity::Ctx {
        players: vec![voxelcraft::entity::Target::new(PlayerId::HOST, FEET, false)],
        daylight: 0.,
        spawn_light: voxelcraft::simulation::lighting::SpawnLight::NIGHT,
        raining: false,
        spawning: false,
        dimension: Dimension::Overworld,
    };
    g.entities.update(voxelcraft::simulation::TICK_SECONDS, &g.world, &ctx);
    assert!(rides(&g).is_some(), "still riding");
    let (cow, zombie) = (g.mob(MobKind::Cow), g.mob(MobKind::Zombie));
    let want = cow.pos.y + f64::from(1.36875f32) - f64::from(0.7f32);
    assert!((zombie.pos.y - want).abs() < 1e-9, "{} {want}", zombie.pos.y);
    assert_eq!(g.ok("ride @e[type=zombie,limit=1] dismount"), "Zombie stopped riding Cow");
    let (cow, zombie) = (g.mob(MobKind::Cow), g.mob(MobKind::Zombie));
    assert_eq!(zombie.pos, cow.pos + DVec3::Y * cow.shape().height);
}
