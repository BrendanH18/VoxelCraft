//! v1.12 Track 6. A written book resolves when used, while set_lore uses
//! the loot entity at the instant the function runs.
mod common;

use std::sync::Arc;

use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use voxelcraft::agent::{PermissionLevel, item_argument};
use voxelcraft::commands::data::CommandStorage;
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::content::books;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::components::{Payload, WRITTEN_PAGE_LENGTH, WrittenBook, java_json_len};
use voxelcraft::inventory::extra::lore_lines;
use voxelcraft::inventory::{OFFHAND, Stack, stack_from_str, stack_to_string};
use voxelcraft::item::Item;
use voxelcraft::loot_data::validate::{ParamSet, Validator};
use voxelcraft::loot_data::{Ctx, EntityView, Env, Function, NoEnv, Registries};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::text::{self, Text};
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::loot::LootRandom;
use voxelcraft::world::terrain::{Dimension, Generator};

const ADA: DVec3 = DVec3::new(4.5, 145.0, 4.5);
const STAND: IVec3 = IVec3::new(7, 146, 4);

fn sky() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(4)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    w
}

fn play(f: impl FnOnce(&mut Server)) {
    play_with(&Registries::default(), f);
}

fn play_with(registries: &Registries, f: impl FnOnce(&mut Server)) {
    let _packs = common::lock();
    let mut world = sky();
    let mut entities = Entities::new(15);
    let mut ada = PlayerSession::new(PlayerId::HOST, ADA);
    let mut bo = PlayerSession::new(PlayerId(1), ADA + DVec3::X * 4.0);
    ada.set_mode(GameMode::Survival);
    bo.set_mode(GameMode::Survival);
    let players = vec![
        PlayerRef { name: "Ada".into(), selected: 0, session: &mut ada },
        PlayerRef { name: "Bo".into(), selected: 0, session: &mut bo },
    ];
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
    let mut board = Scoreboard::default();
    let mut storage = CommandStorage::default();
    let rules = GameRules::default();
    let mut server = Server::new(players, level.dimension, vec![level], &rules, 15);
    server.scoreboard = Some(&mut board);
    server.storage = Some(&mut storage);
    server.loot.registries = Some(registries);
    f(&mut server);
}

#[track_caller]
fn run(server: &mut Server, line: &str) -> String {
    let reply = server.run(0, PermissionLevel::Owners, line);
    assert!(reply.errors.is_empty(), "{line} failed {reply:?}");
    reply.feedback.join("\n")
}

#[track_caller]
fn use_hand(server: &mut Server, i: usize, permission: PermissionLevel) -> Used {
    let level = &mut server.levels[0];
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    let action = server.players[i].session.use_held(0, level.world, level.entities, &ctx).unwrap().unwrap();
    match action.used {
        Used::OpenBook { slot } => server.resolve_held_book(i, permission, slot),
        Used::LecternBook { cell } | Used::Lectern { cell } => server.resolve_lectern_book(server.dimension, cell),
        other => panic!("unexpected {other:?}"),
    }
    action.used
}

fn reload(stack: Stack) -> Stack {
    let read = stack_from_str(&stack_to_string(Some(stack))).flatten().expect("saved stack");
    assert_eq!(read, stack);
    read
}

fn held(server: &Server, i: usize) -> Stack {
    server.players[i].session.inventory.get(0).unwrap()
}

fn page(book: &WrittenBook, i: usize) -> Text {
    text::read_styled_line(&book.pages[i]).unwrap_or_else(|| Text::plain(&book.pages[i]))
}

fn scores(s: &mut Server) {
    run(s, "scoreboard objectives add count dummy");
    run(s, "scoreboard players set Ada count 17");
    run(s, "scoreboard players set Bo count 5");
}

#[test]
fn offhand_book_uses_actual_reader_once_including_nested_text_and_styles() {
    play(|s| {
        scores(s);
        run(s, r#"summon zombie 8 145 8 {NoAI:1b,CustomName:{text:"Zed",color:"gold"}}"#);
        run(s, r#"data modify storage demo:story text set value {selector:"@s",italic:true}"#);
        run(
            s,
            r#"give Bo written_book[written_book_content={title:"Notes",author:"Ada",generation:1,pages:[
            {raw:{text:"Hello ",color:"red",extra:[{selector:"@s",bold:true}," ",{score:{name:"*",objective:"count"}}]}},
            {selector:"@e[type=zombie]",underlined:true},
            {translate:"demo.welcome",fallback:"%s for %s",with:[{score:{name:"Ada",objective:"count"}},{keybind:"key.jump"}],
               hover_event:{action:"show_text",value:{selector:"@p"}}},
            {nbt:"text",storage:"demo:story",interpret:true},
            {selector:"@a",separator:{text:" & ",color:"green"}},
            {score:{name:"@a",objective:"count"}},
            {score:{name:"@p",objective:"count"}}
        ]}]"#,
        );
        let before = reload(held(s, 1));
        assert!(!books::written(&before).unwrap().resolved);
        assert!(
            run(s, r#"data get entity Bo Inventory[0].components."minecraft:written_book_content".pages[0]"#)
                .contains("selector: \"@s\"")
        );
        s.players[1].session.inventory.swap_offhand(0);
        assert_eq!(use_hand(s, 1, PermissionLevel::Gamemasters), Used::OpenBook { slot: OFFHAND });
        let after = reload(s.players[1].session.inventory.offhand.unwrap());
        let book = books::written(&after).unwrap();
        assert!(book.resolved);
        assert_eq!((&*book.title, &*book.author, book.generation), ("Notes", "Ada", 1));
        let greeting = page(book, 0);
        assert_eq!(greeting.as_str(), "Hello Bo 5");
        let name = greeting.spans().find(|span| span.text == "Bo").unwrap();
        assert_eq!(name.style.color, Some(text::RED));
        assert!(name.style.is_bold() && name.style.hover.is_some() && name.style.click.is_some());
        let mob = page(book, 1);
        assert_eq!(mob.as_str(), "Zed");
        let style = mob.spans().next().unwrap().style;
        assert_eq!(style.color, Some(text::GOLD));
        assert!(style.is_underlined());
        assert_eq!(page(book, 2).with_keys(|_| "J".into()).as_str(), "17 for J");
        assert!(book.pages[2].contains("key.jump") && book.pages[2].contains("Bo"));
        assert!(!book.pages[2].contains("@p"));
        assert_eq!(page(book, 3).as_str(), "Bo");
        assert!(page(book, 3).spans().next().unwrap().style.is_italic());
        assert_eq!(page(book, 4).as_str(), "Ada & Bo");
        assert_eq!(book.pages[5], books::written(&before).unwrap().pages[5], "not a single score holder");
        assert_eq!(page(book, 6).as_str(), "5");
        run(s, "scoreboard players set Bo count 88");
        s.players[0].session.inventory.slots[0] = Some(after);
        assert_eq!(use_hand(s, 0, PermissionLevel::Owners), Used::OpenBook { slot: 0 });
        assert_eq!(held(s, 0), after);
    });
}

#[test]
fn team_decorations_and_score_formats_are_captured_by_both_item_paths() {
    play(|s| {
        scores(s);
        run(s, "team add blue");
        run(s, "team join blue Bo");
        run(s, r#"team modify blue prefix {text:"Guide ",bold:true}"#);
        run(s, r#"scoreboard objectives modify count numberformat styled {color:"gold",underlined:true}"#);
        run(
            s,
            r#"give Bo written_book[written_book_content={title:"Hike",author:"A",pages:[
            {selector:"@s"},{score:{name:"*",objective:"count"}}]}]"#,
        );
        use_hand(s, 1, PermissionLevel::Gamemasters);
        run(s, "give Ada compass");
        run(
            s,
            r#"execute as Bo run item modify entity Ada weapon.mainhand {type:"set_lore",
            mode:"append",entity:"this",lore:[{selector:"@s"},{score:{name:"*",objective:"count"}}]}"#,
        );
        run(s, "team leave Bo");
        run(s, "scoreboard players display numberformat Bo count blank");
        let book = books::written(&reload(held(s, 1))).unwrap();
        for lines in [vec![page(book, 0), page(book, 1)], lore_lines(&reload(held(s, 0)))] {
            assert_eq!(lines[0].as_str(), "Guide Bo");
            assert!(lines[0].spans().next().unwrap().style.is_bold());
            assert_eq!(lines[1].as_str(), "5");
            let style = lines[1].spans().next().unwrap().style;
            assert!(style.is_underlined());
            assert_eq!(style.color, Some(text::GOLD));
        }
    });
}

#[test]
fn nbt_keeps_the_same_number_colours_in_mod_text_books_and_lore() {
    use voxelcraft::commands::players::TextLimits;
    play(|s| {
        run(s, "data modify storage demo:story count set value 12");
        let lines = json!([
            {"nbt":"count","storage":"demo:story","color":"red","italic":false,"extra":[" left"]},
            {"nbt":"count","storage":"demo:story","color":"red","italic":false,"plain":true}
        ]);
        run(s, &format!(r#"give Bo written_book[written_book_content={{title:"Stock",author:"Ada",pages:{lines}}}]"#));
        use_hand(s, 1, PermissionLevel::Gamemasters);
        run(s, "give Ada compass");
        run(
            s,
            &format!(
                r#"item modify entity Ada weapon.mainhand {{type:"set_lore",mode:"append",entity:"this",lore:{lines}}}"#
            ),
        );
        let book = books::written(&reload(held(s, 1))).unwrap();
        let lore = lore_lines(&reload(held(s, 0)));
        let limits = TextLimits { tests: 100, reads: 1, bytes: 10 };
        for (i, component) in lines.as_array().unwrap().iter().enumerate() {
            let message = s.mod_text(component).unwrap();
            let (resolved, work) = s.resolve_mod_text(&message, Some(1), STAND, &limits);
            let shown = resolved.unwrap();
            assert_eq!(work.reads, 1);
            assert_eq!(shown, page(book, i));
            assert_eq!(shown, lore[i]);
            let short = TextLimits { bytes: shown.len() - 1, ..limits };
            assert!(s.resolve_mod_text(&message, Some(1), STAND, &short).0.is_err());
        }
        assert_eq!(lore[0].as_str(), "12 left");
        assert_eq!(lore[0].style_at(0).color, Some(text::GOLD));
        assert_eq!(lore[0].style_at(2).color, Some(text::RED));
        assert_eq!(lore[1].as_str(), "12");
        assert_eq!(lore[1].style_at(0).color, Some(text::RED));
    });
}

#[test]
fn selector_permission_failures_are_per_page_and_cannot_be_retried_as_op() {
    play(|s| {
        scores(s);
        run(
            s,
            r#"give Bo written_book[written_book_content={title:"P",author:"A",pages:[
            {selector:"@s"},{score:{name:"@p",objective:"count"}},{nbt:"Pos",entity:"@e"},
            {text:"hover",hover_event:{action:"show_text",value:{selector:"@a"}}},
            {score:{name:"*",objective:"count"}},{selector:"Ada"},{score:{name:"Ada",objective:"count"}}
        ]}]"#,
        );
        let before = books::written(&held(s, 1)).unwrap();
        use_hand(s, 1, PermissionLevel::All);
        let read = reload(held(s, 1));
        let b = books::written(&read).unwrap();
        assert!(b.resolved);
        assert_eq!(&b.pages[..4], &before.pages[..4]);
        assert_eq!(page(b, 4).as_str(), "5");
        assert_eq!(page(b, 5).as_str(), "Ada");
        assert_eq!(page(b, 6).as_str(), "17");
        s.resolve_held_book(1, PermissionLevel::Owners, 0);
        assert_eq!(held(s, 1), read);
    });
}

#[test]
fn reader_data_and_component_fallbacks_resolve_without_running_clicks() {
    play(|s| {
        scores(s);
        run(s, "experience add Bo 12 levels");
        s.scoreboard.as_mut().unwrap().set("@fake", "count", 45, None);
        run(s, r#"data modify storage demo:story word set value "Ink""#);
        run(s, r#"data modify storage demo:story cycle set value {nbt:"cycle",storage:"demo:story",interpret:true}"#);
        run(
            s,
            r#"give Bo written_book[written_book_content={title:"Data",author:"A",pages:[
            {nbt:"XpLevel",entity:"@s",plain:1b},{nbt:"XpLevel",entity:"Bo"},
            {nbt:"word",storage:"demo:story",plain:true},
            {score:{name:"bo",objective:"count"},click_event:{action:"run_command",command:"/kill @s"}},
            {nbt:"cycle",storage:"demo:story",interpret:true},
            [{text:"Result ",bold:true},{selector:"@p",italic:true}],
            {nbt:"word",source:"storage",entity:"@s",storage:"demo:story",interpret:true},
            {score:{name:"@fake",objective:"count"}},
            {selector:"@s",click_event:{action:"copy_to_clipboard",value:"Mine"},
                hover_event:{action:"show_text",value:{selector:"Ada"}}}
        ]}]"#,
        );
        use_hand(s, 1, PermissionLevel::Gamemasters);
        let book = books::written(&reload(held(s, 1))).unwrap();
        assert_eq!(page(book, 0).as_str(), "12");
        assert_eq!(page(book, 1).as_str(), "12");
        assert_eq!(page(book, 1).spans().next().unwrap().style.color, Some(text::GOLD));
        assert_eq!(page(book, 2).as_str(), r#""Ink""#);
        assert_eq!(page(book, 3).as_str(), "5");
        assert!(page(book, 3).spans().next().unwrap().style.click.is_some());
        assert!(!s.players[1].session.vitals.is_dead());
        assert!(book.pages[4].contains("cycle"), "the depth limit leaves the remaining component unresolved");
        assert_eq!(page(book, 5).as_str(), "Result Bo");
        assert_eq!(page(book, 6).as_str(), "Ink");
        assert_eq!(page(book, 7).as_str(), "45");
        let reader = page(book, 8);
        let style = reader.spans().next().unwrap().style;
        assert!(matches!(style.click.as_deref(), Some(text::ClickEvent::CopyToClipboard(value)) if value == "Mine"));
        assert!(matches!(style.hover.as_deref(), Some(text::HoverEvent::ShowText(label)) if label.as_str() == "Ada"));
        assert_eq!(style.insertion.as_deref(), Some("Bo"));
    });
}

#[test]
fn signed_and_pre_resolved_books_remain_literal_including_after_cloning() {
    play(|s| {
        let markup = format!("{}{}", text::STYLED_LINE, r#"{"selector":"@s"}"#);
        let blank = Stack::new(Item::WRITABLE_BOOK, 1);
        let signed = books::sign(blank, std::slice::from_ref(&markup), "Test", "Ada").unwrap();
        let copy = books::clone_result(&[signed, blank]).unwrap();
        let cloned = books::written(&reload(copy)).unwrap();
        assert_eq!(cloned.generation, 1);
        assert!(cloned.resolved);
        assert_eq!(page(cloned, 0).as_str(), markup);
        let preset = item_argument::parse(
            r#"written_book[written_book_content={title:"Done",author:"Bo",resolved:true,pages:[{selector:"@a"}]}]"#,
        )
        .unwrap();
        for stack in [signed, copy, preset] {
            s.players[0].session.inventory.slots[0] = Some(stack);
            use_hand(s, 0, PermissionLevel::Owners);
            assert_eq!(reload(held(s, 0)), stack);
        }
    });
}

#[test]
fn old_lecterns_queue_one_resolution_and_keep_the_page_and_signal() {
    play(|s| {
        scores(s);
        let mut old = sky();
        old.set_block(STAND, Block(voxelcraft::world::workstations::LECTERN_BASE));
        let stack = item_argument::parse(
            r#"written_book[written_book_content={title:"Old",author:"Bo",pages:["a","b",{selector:"@p"}]}]"#,
        )
        .unwrap();
        assert!(old.place_lectern_book(STAND, stack));
        assert!(old.set_lectern_page(STAND, 2));
        let saved = old.workstations_to_string();
        let world = &mut s.levels[0].world;
        world.set_block(STAND, old.get_block(STAND).unwrap());
        world.load_workstations(&saved);
        assert_eq!(world.take_loaded_books(), [STAND]);
        assert!(world.take_loaded_books().is_empty());
        let before = *world.lectern_at(STAND).unwrap();
        s.resolve_lectern_book(s.dimension, STAND);
        let after = *s.levels[0].world.lectern_at(STAND).unwrap();
        assert_eq!((after.page, after.signal()), (before.page, before.signal()));
        assert_eq!(page(books::written(&after.book).unwrap(), 2).as_str(), "Bo");
        assert_eq!(s.levels[0].world.get_block(STAND), old.get_block(STAND));
    });
}

#[test]
fn placing_one_book_uses_the_lectern_source_and_preserves_the_other_copy() {
    play(|s| {
        scores(s);
        run(
            s,
            r#"give Ada written_book[written_book_content={title:"Lectern",author:"Ada",pages:[
            {selector:"@s"},{selector:"@p"},{score:{name:"@p",objective:"count"}},{score:{name:"*",objective:"count"}}
        ]}] 2"#,
        );
        assert_eq!(held(s, 0).count, 2);
        s.levels[0].world.set_block(STAND, Block(voxelcraft::world::workstations::LECTERN_BASE));
        assert_eq!(use_hand(s, 0, PermissionLevel::All), Used::LecternBook { cell: STAND });
        assert_eq!(held(s, 0).count, 1);
        assert!(!books::written(&held(s, 0)).unwrap().resolved);
        let placed = *s.levels[0].world.lectern_at(STAND).unwrap();
        assert_eq!((placed.book.count, placed.page, placed.signal()), (1, 0, 1));
        let book = books::written(&placed.book).unwrap();
        assert!(book.resolved);
        assert_eq!(page(book, 0).as_str(), "");
        assert_eq!(page(book, 1).as_str(), "Bo");
        assert_eq!(page(book, 2).as_str(), "5");
        assert_eq!(page(book, 3).as_str(), "");
        assert!(s.players[0].session.turn_lectern_page(s.levels[0].world, STAND, 2).unwrap());
        let saved = s.levels[0].world.workstations_to_string();
        let mut back = sky();
        back.load_workstations(&saved);
        assert!(back.take_loaded_books().is_empty());
        assert_eq!(back.lectern_at(STAND).unwrap().page, 2);
        assert_eq!(back.take_lectern_book(STAND), Some(placed.book));
        run(s, "scoreboard players set Bo count 99");
        assert_eq!(use_hand(s, 0, PermissionLevel::Owners), Used::Lectern { cell: STAND });
        assert_eq!(s.levels[0].world.lectern_at(STAND).unwrap().book, placed.book);
        assert_eq!(s.levels[0].world.lectern_at(STAND).unwrap().page, 2);
    });
}

#[test]
fn an_oversized_expansion_keeps_the_entire_original_and_marks_it_resolved() {
    play(|s| {
        scores(s);
        let original = item_argument::parse(&format!(
            r#"written_book[written_book_content={{title:"Large",author:"Ada",pages:[
            {{score:{{name:"*",objective:"count"}}}},{{text:"{}",extra:[{{selector:"@s"}}]}}
            ]}}]"#,
            "x".repeat(WRITTEN_PAGE_LENGTH - 100)
        ))
        .unwrap();
        s.players[0].session.inventory.slots[0] = Some(original);
        use_hand(s, 0, PermissionLevel::Owners);
        let read = reload(held(s, 0));
        let b = books::written(&read).unwrap();
        assert!(b.resolved);
        assert_eq!(b.pages, books::written(&original).unwrap().pages);
        assert_eq!(java_json_len(&"😀".repeat(16382)), 32766);
        assert_eq!(java_json_len("\u{2028}\""), 10);
        let mut max = WrittenBook { pages: vec!["a".repeat(32765)], ..Default::default() };
        assert!(Payload::WrittenBook(max.clone()).is_valid());
        max.pages[0].push('b');
        assert!(!Payload::WrittenBook(max).is_valid());
        for page in [r#"{selector:"@bad"}"#, r#"{text:"a",color:"bad"}"#, "42", "[]"] {
            assert!(
                item_argument::parse(&format!(
                    r#"written_book[written_book_content={{title:"Bad",author:"A",pages:["ok",{page}]}}]"#
                ))
                .is_err(),
                "{page}"
            );
        }
        for invalid in [
            r#"{title:"T"}"#,
            r#"{title:"T",author:"A",generation:4}"#,
            r#"{title:"T",author:"A",generation:-1}"#,
            r#"{title:"T",author:"A",resolved:"yes"}"#,
            r#"{title:{raw:"Book",filtered:7},author:"A"}"#,
            r#"{title:"Book",author:"A",pages:[{raw:"Ink",filtered:{selector:"@q"}}]}"#,
            r#"{title:"123456789012345678901234567890123",author:"A"}"#,
        ] {
            assert!(
                item_argument::parse(&format!("written_book[written_book_content={invalid}]")).is_err(),
                "{invalid}"
            );
        }
    });
}

fn lore(s: Stack) -> Vec<String> {
    lore_lines(&s).into_iter().map(Text::into_string).collect()
}

fn modify(s: Stack, change: Value) -> Stack {
    let mut rng = LootRandom::new(12);
    let mut ctx = Ctx::new(&NoEnv, &mut rng);
    Function::parse(&change).unwrap().apply(Some(s), &mut ctx).unwrap()
}

#[test]
fn list_operations_have_java_offsets_default_size_and_atomic_limits() {
    let _packs = common::lock();
    let start = item_argument::parse(r#"stick[custom_name="Test",lore=["a","b","c"]]"#).unwrap();
    let apply = |mut v: Value| {
        v["type"] = json!("minecraft:set_lore");
        let changed = reload(modify(start, v));
        assert_eq!(changed.name, start.name);
        lore(changed)
    };
    assert_eq!(apply(json!({"mode":"append","lore":["d"]})), ["a", "b", "c", "d"]);
    assert_eq!(apply(json!({"mode":"replace_all","lore":["x"]})), ["x"]);
    assert!(apply(json!({"mode":"replace_all","lore":[]})).is_empty());
    assert_eq!(apply(json!({"mode":"insert","lore":["x"]})), ["x", "a", "b", "c"]);
    assert_eq!(apply(json!({"mode":"insert","offset":3,"lore":["x"]})), ["a", "b", "c", "x"]);
    assert_eq!(apply(json!({"mode":"insert","offset":4,"lore":["x"]})), ["a", "b", "c"]);
    assert_eq!(apply(json!({"mode":"replace_section","offset":1,"lore":["x"]})), ["a", "x", "c"]);
    assert_eq!(apply(json!({"mode":"replace_section","offset":1,"size":0,"lore":["x"]})), ["a", "x", "b", "c"]);
    assert_eq!(apply(json!({"mode":"replace_section","offset":1,"size":256,"lore":[]})), ["a"]);
    assert_eq!(apply(json!({"mode":"replace_section","offset":4,"size":0,"lore":["x"]})), ["a", "b", "c"]);
    assert_eq!(apply(json!({"mode":"append","lore":vec!["x";253]})).len(), 256);
    assert_eq!(apply(json!({"mode":"append","lore":vec!["x";254]})), ["a", "b", "c"]);
    assert_eq!(
        apply(json!({"mode":"replace_all","condition":{"type":"random_chance","chance":0},"lore":[]})),
        ["a", "b", "c"]
    );
    for mut invalid in [
        json!({"mode":"append"}),
        json!({"lore":[]}),
        json!({"mode":"bad","lore":[]}),
        json!({"mode":"insert","offset":-1,"lore":[]}),
        json!({"mode":"insert","offset":1.5,"lore":[]}),
        json!({"mode":"replace_section","size":257,"lore":[]}),
        json!({"mode":"replace_section","size":-1,"lore":[]}),
        json!({"mode":"append","lore":vec!["x";257]}),
        json!({"mode":"append","lore":{}}),
        json!({"mode":"append","lore":[{"selector":"@q"}]}),
        json!({"mode":"append","lore":[{"nbt":"Pos foo","entity":"@s"}]}),
        json!({"mode":"append","lore":[{"nbt":"x","block":"~ ~ ~ 1"}]}),
        json!({"mode":"append","lore":[{"nbt":"word","entity":"@s","source":"block"}]}),
        json!({"mode":"append","lore":[{"nbt":"word","entity":"@s","interpret":true,"plain":true}]}),
        json!({"mode":"append","lore":[{"color":"red"}]}),
        json!({"mode":"append","lore":[],"entity":"block_entity"}),
    ] {
        invalid["type"] = json!("set_lore");
        assert!(Function::parse(&invalid).is_err(), "{invalid}");
    }
}

#[test]
fn modifier_uses_executor_instead_of_recipient_and_keeps_unchosen_lines_dynamic() {
    play(|s| {
        scores(s);
        run(s, "give Bo stick");
        run(
            s,
            r#"execute positioned 8.5 145 4.5 run item modify entity Bo weapon.mainhand {type:"minecraft:set_lore",mode:"append",entity:"this",lore:[
                {selector:"@s",color:"green",italic:false},{score:{name:"*",objective:"count"}},
                {selector:"@p"},{score:{name:"@a",objective:"count"}}]}"#,
        );
        let modified = reload(held(s, 1));
        assert_eq!(lore(modified), ["Ada", "17", "Ada", ""]);
        let lines = lore_lines(&modified);
        let style = lines[0].spans().next().unwrap().style;
        assert_eq!(style.color, Some(text::GREEN));
        assert!(!style.is_italic());
        let raw = &modified.extra.unwrap().lore;
        assert!(raw[3].contains("@a"));
        run(s, r#"item modify entity Bo weapon.mainhand {type:"set_lore",mode:"append",lore:[{selector:"@s"}]}"#);
        let back = reload(held(s, 1));
        assert!(back.extra.unwrap().lore[4].contains("selector"));
        let shown = run(s, r#"data get entity Bo Inventory[0].components."minecraft:lore""#);
        assert!(shown.contains("selector: \"@s\"") && shown.contains("Ada"), "{shown}");
        let denied = s.run(
            1,
            PermissionLevel::All,
            r#"item modify entity Bo weapon.mainhand {type:"set_lore",mode:"replace_all",lore:[]}"#,
        );
        assert!(!denied.errors.is_empty());
        let invalid = s.run(
            0,
            PermissionLevel::Owners,
            r#"item modify entity Bo weapon.mainhand {type:"set_lore",mode:"replace_all",lore:[],entity:"attacker"}"#,
        );
        assert!(!invalid.errors.is_empty());
        assert_eq!(back, held(s, 1));
    });
}

#[test]
fn loot_table_and_referenced_item_modifier_share_the_same_entity_and_validation() {
    let _packs = common::lock();
    struct Scores;
    impl Env for Scores {
        fn score(&self, holder: &str, objective: &str) -> Option<i32> {
            (holder == "Bo" && objective == "count").then_some(7)
        }
    }
    let change = json!({"type":"minecraft:set_lore","entity":"attacker","mode":"replace_all","lore":[
        {"selector":"@s","bold":true},{"score":{"name":"*","objective":"count"}},{"selector":"@e[type=zombie]"}
    ]});
    let table = json!({"pools":[{"rolls":1,"entries":[{"type":"item","name":"stick","modifier":"test:drop"}]}]});
    let regs = Registries::from_sources(
        &[],
        &[("test:drop".into(), change.to_string().into_bytes())],
        &[("test:table".into(), table.to_string().into_bytes())],
        &[],
    );
    assert!(regs.errors.is_empty(), "{:?}", regs.errors);
    let table = &regs.loot_tables["test:table"];
    let mut v = Validator::new(ParamSet::COMMAND_MODIFIER, Some(&regs));
    v.table("table", table);
    assert!(!v.problems.is_empty());
    let mut v = Validator::new(ParamSet::ENTITY, Some(&regs));
    v.table("table", table);
    assert!(v.problems.is_empty(), "{:?}", v.problems);
    let mut rng = LootRandom::new(4);
    let mut ctx = Ctx::new(&Scores, &mut rng);
    ctx.registries = Some(&regs);
    let victim = EntityView { kind: "minecraft:zombie".into(), custom_name: Some("Zed".into()), ..Default::default() };
    let attacker = EntityView { kind: "minecraft:player".into(), holder: Some("Bo".into()), ..Default::default() };
    ctx.this = Some(&victim);
    ctx.attacker = Some(&attacker);
    ctx.attacking_player = Some(&attacker);
    let drops = table.roll(&mut ctx);
    assert_eq!(drops.len(), 1);
    assert_eq!(lore(reload(drops[0])), ["Bo", "7", "Zed"]);
    ctx.attacker = None;
    let without = table.roll(&mut ctx);
    assert!(without[0].extra.unwrap().lore[0].contains("selector"));
}

#[test]
fn every_lore_entity_target_uses_only_its_own_parameter() {
    let _packs = common::lock();
    let targets = ["this", "attacker", "direct_attacker", "attacking_player", "target_entity", "interacting_entity"];
    let people = targets.map(|name| EntityView {
        kind: "minecraft:player".into(),
        holder: Some(name.into()),
        ..Default::default()
    });
    let mut random = LootRandom::new(22);
    let mut ctx = Ctx::new(&NoEnv, &mut random);
    ctx.this = Some(&people[0]);
    ctx.attacker = Some(&people[1]);
    ctx.direct_attacker = Some(&people[2]);
    ctx.attacking_player = Some(&people[3]);
    ctx.target_entity = Some(&people[4]);
    ctx.interacting_entity = Some(&people[5]);
    let mut stack = Some(Stack::new(Item::STICK, 1));
    for target in targets {
        let function = Function::parse(&json!({
            "type":"set_lore","mode":"append","entity":target,"lore":[{"selector":"@s"}]
        }))
        .unwrap();
        stack = function.apply(stack, &mut ctx);
    }
    assert_eq!(lore(reload(stack.unwrap())), targets);
}

#[test]
fn an_installed_game_table_labels_actual_mob_drops() {
    let _packs = common::lock();
    let dir = common::world_dir("books-lore", "drops");
    common::pack(
        &dir,
        "labels",
        &[(
            "data/minecraft/loot_table/entities/zombie.json",
            r#"{
        "type":"minecraft:entity","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stick",
        "modifier":{"type":"minecraft:set_lore","mode":"append","entity":"this","lore":[
            {"selector":"@s","color":"gold"},{"selector":"@e[type=zombie]"}]}}]}]
    }"#,
        )],
    );
    let _manager = common::install(&dir);
    let mut entities = Entities::new(8);
    entities.spawn(MobKind::Zombie, ADA);
    entities.ensure_mob_ids();
    entities.mobs[0].name = voxelcraft::inventory::StackName::new("Zed").unwrap();
    let mut data = voxelcraft::loot_data::lore::GameText::new(
        None,
        &Scoreboard::default(),
        &CommandStorage::default(),
        Vec::new(),
    );
    data.add_level(Dimension::Overworld, &entities);
    entities.loot_text = Some(Arc::new(data));
    assert_eq!(entities.melee_for(0, DVec3::X, None, 100.0, false, None, PlayerId::HOST), Some(MobKind::Zombie));
    let drop = entities.items.iter().find(|e| e.stack.item == Item::STICK).expect("game loot").stack;
    assert_eq!(lore(reload(drop)), ["Zed", ""]);
    assert_eq!(lore_lines(&drop)[0].spans().next().unwrap().style.color, Some(text::GOLD));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_fishing_table_uses_the_hook_and_its_level_for_world_limited_selectors() {
    use voxelcraft::loot_data::lore::{GameText, Scope};
    use voxelcraft::scoreboard::Criterion;
    let _packs = common::lock();
    let dir = common::world_dir("books-lore", "reel");
    common::pack(
        &dir,
        "reel",
        &[(
            "data/minecraft/loot_table/gameplay/fishing.json",
            r#"{"type":"minecraft:fishing","pools":[
                {"rolls":1,"entries":[{"type":"item","name":"cod"}]},
                {"rolls":1,"condition":{"type":"location_check","predicate":{"dimension":"minecraft:the_end"}},
                 "entries":[{"type":"item","name":"salmon"}]}
            ],
            "modifier":{"type":"set_lore","entity":"this","mode":"append","lore":[
                {"selector":"@s"},{"selector":"@p[distance=..8]"},
                {"score":{"name":"@p[distance=..8]","objective":"count"}},{"selector":"@a"}
            ]}}"#,
        )],
    );
    let _manager = common::install(&dir);
    assert_eq!(voxelcraft::datapack::game_loot::text_scope(), Scope::Players);
    let mut board = Scoreboard::default();
    board.add_objective("count", Criterion::Dummy, "Count");
    board.set("Bo", "count", 7, None);
    let players = [("Ada", "minecraft:overworld", ADA), ("Bo", "minecraft:the_end", ADA + DVec3::Z * 3.0)]
        .into_iter()
        .enumerate()
        .map(|(i, (name, level, pos))| {
            let mut view = PlayerSession::new(PlayerId(i as u32), pos).loot_view(0);
            view.holder = Some(name.into());
            view.dimension = level.into();
            view
        })
        .collect();
    let world = sky();
    let mut entities = Entities::new(4);
    entities.dimension = Dimension::End;
    entities.loot_text = Some(Arc::new(GameText::new(None, &board, &CommandStorage::default(), players)));
    entities.cast_bobber(PlayerId(1), ADA, DVec3::X, 0, 0);
    entities.bobbers[0].biting = true;
    assert_eq!(entities.reel(PlayerId(1), ADA, 0, &world, &mut LootRandom::new(1)), Some(1));
    let drop = entities.items.iter().find(|e| e.stack.item == Item::COD).expect("fishing drop").stack;
    assert_eq!(lore(reload(drop)), ["Fishing Bobber", "Bo", "7", "Ada, Bo"]);
    assert!(!entities.items.iter().any(|e| e.stack.item == Item::SALMON));
    // A real End level supplies both the location predicate and the hook's
    // selectors. Ada is closer, but in another level.
    let end = World::new_remote(Arc::new(world.generator.sibling(Dimension::End)), 2);
    entities.items.clear();
    entities.cast_bobber(PlayerId(1), ADA, DVec3::X, 0, 0);
    entities.bobbers[0].biting = true;
    assert_eq!(entities.reel(PlayerId(1), ADA, 0, &end, &mut LootRandom::new(1)), Some(1));
    let salmon = entities.items.iter().find(|e| e.stack.item == Item::SALMON).expect("End catch").stack;
    assert_eq!(lore(reload(salmon)), ["Fishing Bobber", "Bo", "7", "Ada, Bo"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn named_modifier_and_loot_command_resolve_the_execution_context() {
    let modifier = json!({
        "type":"minecraft:set_lore", "mode":"append", "entity":"this",
        "lore":[{"selector":"@s"}, {"score":{"name":"*","objective":"count"}}, {"nbt":"word","storage":"demo:story","interpret":true}]
    });
    let table = json!({"pools":[{"rolls":1,"entries":[{"type":"item","name":"stick"}]}],"modifier":"demo:label"});
    let regs = Registries::from_sources(
        &[],
        &[("demo:label".into(), modifier.to_string().into_bytes())],
        &[("demo:gift".into(), table.to_string().into_bytes())],
        &[],
    );
    assert!(regs.errors.is_empty(), "{:?}", regs.errors);
    play_with(&regs, |s| {
        scores(s);
        run(s, r#"data modify storage demo:story word set value {selector:"@p",color:"blue"}"#);
        run(s, "loot give Bo loot demo:gift");
        let dropped = reload(held(s, 1));
        assert_eq!(lore(dropped), ["Ada", "17", "Ada"]);
        assert_eq!(lore_lines(&dropped)[2].spans().next().unwrap().style.color, Some(text::BLUE));
        run(s, "execute as Bo run item modify entity Bo weapon.mainhand demo:label");
        assert_eq!(lore(reload(held(s, 1))), ["Ada", "17", "Ada", "Bo", "5", "Bo"]);
    });
}

#[test]
fn real_game_block_roll_uses_id_for_coincident_players_scores_and_storage() {
    use voxelcraft::datapack::game_loot::{self, Break};
    use voxelcraft::loot_data::lore::GameText;
    use voxelcraft::nbt::{Compound, Tag};
    use voxelcraft::scoreboard::Criterion;
    let _packs = common::lock();
    let dir = common::world_dir("books-lore", "mining");
    common::pack(
        &dir,
        "labels",
        &[
            (
                "data/minecraft/loot_table/blocks/stone.json",
                r#"{
            "type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"item","name":"stick"}]}],
            "modifier":"demo:stamp"
        }"#,
            ),
            (
                "data/demo/item_modifier/stamp.json",
                r#"{
            "type":"minecraft:set_lore","entity":"this","mode":"append",
            "lore":[{"selector":"@s"},{"score":{"name":"*","objective":"count"}},
                {"selector":"@a[scores={count=10..}]"},{"nbt":"label","storage":"demo:mine","interpret":true},
                {"selector":"@e[type=sheep,distance=..10]"},{"nbt":"XpLevel","entity":"@s","plain":true}]
        }"#,
            ),
        ],
    );
    let _manager = common::install(&dir);
    assert_eq!(game_loot::text_scope(), voxelcraft::loot_data::lore::Scope::Entities);
    let mut board = Scoreboard::default();
    board.add_objective("count", Criterion::Dummy, "Count");
    board.set("Bo", "count", 3, None);
    board.set("Ada", "count", 14, None);
    let mut storage = CommandStorage::default();
    let mut tag = Compound::new();
    tag.put("label", Tag::string("Gem"));
    storage.set("demo:mine", tag);
    let mut world = sky();
    let mut entities = Entities::new(4);
    entities.spawn(MobKind::Sheep, ADA + DVec3::Z);
    entities.spawn(MobKind::Sheep, ADA + DVec3::Z * 15.0);
    let refresh = |world: &mut World, board: &Scoreboard, storage: &CommandStorage| {
        let players = [("Ada", PlayerId::HOST), ("Bo", PlayerId(1))]
            .into_iter()
            .map(|(name, id)| {
                let mut view = PlayerSession::new(id, ADA).loot_view(0);
                view.holder = Some(name.into());
                view.dimension = "minecraft:overworld".into();
                view
            })
            .collect();
        let mut game = GameText::new(world.loot_text.as_deref(), board, storage, players);
        game.add_level(Dimension::Overworld, &entities);
        world.loot_text = Some(Arc::new(game));
    };
    let roll = |w: &mut World| {
        let how = Break { breaker: Some(ADA), player: Some(PlayerId(1)), ..Default::default() };
        w.pack_block_drops(STAND, Block::STONE, how).unwrap()[0]
    };
    refresh(&mut world, &board, &storage);
    let first = reload(roll(&mut world));
    assert_eq!(lore(first), ["Bo", "3", "Ada", "Gem", "Sheep", "0"]);
    assert!(lore_lines(&first)[0].spans().next().unwrap().style.hover.is_some());
    board.set("Bo", "count", 19, None);
    storage.set("demo:mine", Compound::new());
    refresh(&mut world, &board, &storage);
    assert_eq!(lore(reload(roll(&mut world))), ["Bo", "19", "Ada, Bo", "", "Sheep", "0"]);
    assert_eq!(lore(first), ["Bo", "3", "Ada", "Gem", "Sheep", "0"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn setblock_loads_and_resolves_the_lectern_without_overriding_its_block_state() {
    use voxelcraft::world::{block::Facing, workstations::lectern_state};

    play(|s| {
        scores(s);
        let input = r#"setblock 7 146 4 lectern[has_book=true,facing=west,powered=false]{Book:{
            id:"minecraft:written_book",count:1,components:{"minecraft:written_book_content":{
            title:"A score",author:"Ada",pages:[{selector:"@p"},{score:{name:"@p",objective:"count"}}]}}},
            Page:99}"#;
        run(s, input);
        let world = &*s.levels[0].world;
        assert_eq!(world.get_block(STAND), Some(lectern_state(Facing::West, true, false)));
        let first = *world.lectern_at(STAND).unwrap();
        assert_eq!(first.page, 1);
        let book = books::written(&first.book).unwrap();
        assert!(book.resolved);
        assert_eq!(page(book, 0).as_str(), "Bo");
        assert_eq!(page(book, 1).as_str(), "5");
        let mut back = sky();
        back.load_workstations(&world.workstations_to_string());
        assert_eq!(back.lectern_at(STAND), Some(&first));
        assert!(back.take_loaded_books().is_empty());

        assert_eq!(s.run(0, PermissionLevel::Owners, input).errors, ["Could not set the block"]);
        run(s, "scoreboard players set Bo count 83");
        run(s, input);
        let changed = s.levels[0].world.lectern_at(STAND).unwrap();
        assert_eq!(page(books::written(&changed.book).unwrap(), 1).as_str(), "83");
        run(s, "setblock 7 146 4 lectern[has_book=true,facing=west]{}");
        assert!(s.levels[0].world.lectern_at(STAND).is_none());
        assert_eq!(s.levels[0].world.get_block(STAND), Some(lectern_state(Facing::West, true, false)));
        run(s, "setblock 7 146 4 lectern");
        assert_eq!(s.levels[0].world.get_block(STAND), Some(lectern_state(Facing::North, false, false)));
        run(s, r#"setblock 7 146 4 lectern[has_book=true]{Book:{id:"minecraft:writable_book",count:1}}"#);
        assert_eq!(s.levels[0].world.lectern_at(STAND).unwrap().book.item, Item::WRITABLE_BOOK);
    });
}

#[test]
fn cloning_and_comparing_lecterns_keeps_the_resolved_book_and_each_open_page() {
    play(|s| {
        scores(s);
        let copy = STAND + IVec3::X;
        let moved = copy + IVec3::X;
        run(
            s,
            r#"setblock 7 146 4 lectern[has_book=true]{Book:{id:"minecraft:written_book",count:1,components:{
                "minecraft:written_book_content":{title:"A copy",author:"Ada",pages:[
                    {score:{name:"Bo",objective:"count"}},"two"
                ]}}},Page:1}"#,
        );
        let original = *s.levels[0].world.lectern_at(STAND).unwrap();
        assert_eq!(original.page, 1);
        assert_eq!(page(books::written(&original.book).unwrap(), 0).as_str(), "5");
        run(s, "scoreboard players set Bo count 83");
        run(s, "clone 7 146 4 7 146 4 8 146 4");
        assert_eq!(s.levels[0].world.lectern_at(copy), Some(&original));
        let compare = "execute if blocks 7 146 4 7 146 4 8 146 4 all";
        run(s, compare);
        run(s, "data modify block 8 146 4 Page set value 0");
        assert_eq!(s.run(0, PermissionLevel::Owners, compare).errors, ["Test failed"]);
        assert_eq!(s.levels[0].world.lectern_at(STAND), Some(&original));

        run(s, "clone 7 146 4 7 146 4 9 146 4 replace move");
        assert!(s.levels[0].world.lectern_at(STAND).is_none());
        assert_eq!(s.levels[0].world.lectern_at(moved), Some(&original));
        run(s, "data remove block 8 146 4 Book");
        run(s, "clone 8 146 4 8 146 4 9 146 4");
        assert!(s.levels[0].world.lectern_at(moved).is_none());
        assert!(s.levels[0].world.lectern_at(copy).is_none());
    });
}

#[test]
fn writing_a_lecterns_book_through_data_resolves_before_the_next_command() {
    play(|s| {
        scores(s);
        let original_state = Block(voxelcraft::world::workstations::LECTERN_FIRST);
        s.levels[0].world.set_block(STAND, original_state);
        run(
            s,
            r#"data merge block 7 146 4 {Book:{id:"minecraft:written_book",count:1,components:{
            "minecraft:written_book_content":{title:"On the stand",author:"Ada",pages:[
                {nbt:"x",block:"~ ~ ~",plain:true},{selector:"@p"},{score:{name:"@p",objective:"count"}}
            ]}}},Page:99}"#,
        );
        let first = *s.levels[0].world.lectern_at(STAND).unwrap();
        let book = books::written(&first.book).unwrap();
        assert!(book.resolved);
        assert_eq!(first.page, 2);
        assert_eq!(page(book, 0).as_str(), "7");
        assert_eq!(page(book, 1).as_str(), "Bo");
        assert_eq!(page(book, 2).as_str(), "5");
        assert!(
            run(s, r#"data get block 7 146 4 Book.components."minecraft:written_book_content".resolved"#)
                .contains("1b")
        );
        run(s, "scoreboard players set Bo count 83");
        run(s, "data modify block 7 146 4 Page set value -1");
        let after = *s.levels[0].world.lectern_at(STAND).unwrap();
        assert_eq!(after.page, 0);
        assert_eq!(after.book, first.book);
        assert_eq!(s.levels[0].world.get_block(STAND), Some(original_state));
        run(s, "data remove block 7 146 4 Book");
        assert!(s.levels[0].world.lectern_at(STAND).is_none());
    });
}

#[test]
fn aggregate_field_limit_keeps_books_and_lore_loadable_without_partial_results() {
    use voxelcraft::nbt::{Compound, Tag};
    play(|s| {
        // Every expanded line passes Java's page limit, but repeating it
        // makes the encoded payload larger than the local 8 MiB field.
        let mut data = Compound::new();
        data.put("body", Tag::String("x".repeat(31_800)));
        s.storage.as_mut().unwrap().set("demo:long", data);
        let entry = r#"{nbt:"body",storage:"demo:long",interpret:true}"#;
        let lines = vec![entry; 210].join(",");
        let book = item_argument::parse(&format!(
            r#"written_book[written_book_content={{title:"Full",author:"A",pages:[{lines}]}}]"#
        ))
        .unwrap();
        s.players[0].session.inventory.slots[0] = Some(book);
        use_hand(s, 0, PermissionLevel::Owners);
        let after = books::written(&reload(held(s, 0))).unwrap();
        assert!(after.resolved);
        assert_eq!(after.pages.len(), 210);
        assert_eq!(after.pages, books::written(&book).unwrap().pages);
        run(s, r#"give Bo stick[lore=["Initial"]]"#);
        let before = held(s, 1);
        run(
            s,
            &format!(
                r#"item modify entity Bo weapon.mainhand {{type:"set_lore",mode:"replace_all",entity:"this",lore:[{lines}]}}"#
            ),
        );
        assert_eq!(reload(held(s, 1)), before);
        assert_eq!(lore(before), ["Initial"]);
    });
}
