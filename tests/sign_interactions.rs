//! v1.12 Track 6. Author signs through the command dispatcher, then use
//! them through the same raycast and hand actions as an ordinary player.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use serde_json::json;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::color::DyeColor;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Server, TitleChange};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::{Stack, extra::with_extra};
use voxelcraft::item::Item;
use voxelcraft::player::EYE_HEIGHT;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::simulation::tick_rate::TickRate;
use voxelcraft::text::{GREEN, RED};
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::storage::{LevelInfo, Storage};
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::wood::signs::Mount;

const P: IVec3 = IVec3::new(10, 141, 10);
const GUEST: PlayerId = PlayerId(17);

struct Scene {
    world: World,
    entities: Entities,
    host: PlayerSession,
    guest: PlayerSession,
    rules: GameRules,
    tick: TickRate,
}

fn aim(player: &mut PlayerSession, eye: DVec3, point: DVec3) {
    let dir = (point - eye).normalize();
    player.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    player.player.yaw = dir.z.atan2(dir.x) as f32;
    player.player.pitch = dir.y.asin() as f32;
}

impl Scene {
    fn new() -> Self {
        Self::in_dimension(Dimension::Overworld)
    }

    fn in_dimension(dimension: Dimension) -> Self {
        let mut world = World::new_remote(Arc::new(Generator::for_dimension(7, dimension)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(P - IVec3::Y, Block::STONE);
        let mut host = PlayerSession::new(PlayerId::HOST, P.as_dvec3() + DVec3::X * 3.0);
        host.operator = true;
        let mut scene = Self {
            world,
            entities: Entities::new(7),
            host,
            guest: PlayerSession::new(GUEST, DVec3::ZERO),
            rules: GameRules::default(),
            tick: TickRate::default(),
        };
        scene.north(true);
        scene
    }

    fn north(&mut self, north: bool) {
        let target = P.as_dvec3() + DVec3::new(0.5, 0.7, 0.5);
        aim(&mut self.guest, target + DVec3::Z * if north { -2.5 } else { 2.5 }, target);
    }

    fn server(&mut self) -> Server<'_> {
        let players = vec![
            PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host },
            PlayerRef { name: "Bo".into(), selected: 0, session: &mut self.guest },
        ];
        let dimension = self.world.generator.dimension;
        let levels = vec![LevelRef { dimension, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, dimension, levels, &self.rules, 7);
        server.tick_rate = Some(&mut self.tick);
        server
    }

    #[track_caller]
    fn author(&mut self, line: &str) -> String {
        let reply = self.server().run(0, PermissionLevel::Gamemasters, line);
        assert!(reply.errors.is_empty(), "{line}: {:?}", reply.errors);
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn use_sign(&mut self) -> Option<Used> {
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        assert_eq!(self.guest.block_target(&self.world).map(|h| h.0), Some(P));
        self.guest.use_held(0, &mut self.world, &mut self.entities, &ctx).unwrap().map(|u| u.used)
    }

    fn dispatch(&mut self) -> Vec<Output> {
        let mut server = self.server();
        server.run_sign_click(1);
        assert!(server.logged.is_empty(), "sign feedback should be silent");
        server.outputs
    }
}

const SIGN: &str = r#"setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[
    {text:"",click_event:{action:"run_command",command:"/tag @s add first"}},
    {text:"Next",click_event:{action:"run_command",command:"execute if entity @s[tag=first] run tag @s add second"}},
    {text:"Test",click_event:{action:"run_command",command:"setblock ~1 ~ ~ stone"}},
    {text:"Gift",click_event:{action:"run_command",command:"give @s diamond 2"}}
],filtered_messages:["safe","2","3","4"]},back_text:{messages:[
    {text:"Back",click_event:{action:"run_command",command:"tag @s add back"}},"","",""
]}}"#;

#[test]
fn author_click_both_sides_and_reload_the_level() {
    let mut s = Scene::new();
    assert!(voxelcraft::commands::handles(SIGN, &[]));
    s.author(SIGN);
    let (state, sign) = s.world.sign_at(P).unwrap();
    assert_eq!(state.mount, Mount::Standing { rotation: 8 });
    assert!(sign.allow_op_features() && !sign.waxed);
    assert_eq!(s.use_sign(), Some(Used::SignUsed { cell: P, waxed: false, hanging: false }));
    assert!(s.dispatch().is_empty());
    assert!(s.guest.tags.has("first") && s.guest.tags.has("second"));
    assert!(!s.guest.tags.has("back") && !s.host.tags.has("first"));
    assert_eq!(s.world.get_block(P + IVec3::X), Some(Block::STONE));
    assert!(s.host.inventory.find(Item::DIAMOND).is_none());
    assert!(!s.guest.operator);
    assert!(s.dispatch().is_empty());
    let diamonds = s.guest.inventory.find(Item::DIAMOND).unwrap();
    assert_eq!(s.guest.inventory.get(diamonds).unwrap().count, 2, "one use can run only once");
    s.north(false);
    assert!(matches!(s.use_sign(), Some(Used::SignUsed { .. })));
    s.dispatch();
    assert!(s.guest.tags.has("back"));

    s.author("data merge block 10 141 10 {is_waxed:true,front_text:{has_glowing_text:true}}");
    s.author("clone 10 141 10 10 141 10 12 141 10 strict");
    let before = s.world.sign_at(P).unwrap().1;
    assert_eq!(s.world.sign_at(P + 2 * IVec3::X).unwrap().1, before);
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sign-{}", std::process::id()));
    let storage = Storage::new(&dir);
    let props = [("wood".into(), s.world.wood_to_string())].into();
    storage.save(&LevelInfo { seed: 7, player: None, props }, &s.world.modified_chunks()).unwrap();
    let mut loaded = Scene::new();
    for (pos, data) in storage.load_chunks().unwrap() {
        loaded.world.receive_chunk(pos, data);
    }
    loaded.world.load_wood(&storage.load_level().unwrap().props["wood"]);
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(loaded.world.sign_at(P).unwrap().1, before);
    assert!(loaded.author("data get block 10 141 10 front_text.filtered_messages[0]").contains("safe"));
    assert!(loaded.author("data get block 10 141 10 front_text.messages[0].click_event.command").contains("first"));
    assert_eq!(loaded.use_sign(), Some(Used::SignUsed { cell: P, waxed: true, hanging: false }));
    loaded.dispatch();
    assert!(loaded.guest.tags.has("second"));
    loaded.north(false);
    loaded.use_sign();
    loaded.dispatch();
    assert!(loaded.guest.tags.has("back"));
}

#[test]
fn region_reload_and_an_interrupted_save_never_revive_a_replaced_signs_grant() {
    use glam::IVec2;
    use voxelcraft::world::region::RegionStore;

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sign-region-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let open = |writable, owned, generation| {
        let (store, damage) = RegionStore::open(dir.clone(), writable).unwrap();
        assert!(damage.is_empty());
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 1);
        world.attach_regions(store, owned, generation, writable);
        world
    };
    let mut s = Scene::new();
    s.world = open(true, Some(Default::default()), 0);
    s.world.load_test_column(IVec2::ZERO, 60);
    s.world.set_block(P - IVec3::Y, Block::STONE);
    s.world.set_block(P + 2 * IVec3::X - IVec3::Y, Block::STONE);
    s.author(SIGN);
    s.author("clone 10 141 10 10 141 10 12 141 10 strict");
    let sign = s.world.sign_at(P).unwrap().1.clone();
    s.world.unload_test_column(IVec2::ZERO);
    s.world.flush_regions().unwrap();
    assert!(s.world.wood_to_string().is_empty());
    s.world.load_test_column(IVec2::ZERO, 60);
    assert_eq!(s.world.sign_at(P).unwrap().1, &sign);
    s.use_sign();
    s.dispatch();
    assert!(s.guest.tags.has("first"));

    // The level file owns this chunk. A subsequent eviction writes the
    // player's replacement and an operator's explicit revocation to disk
    // before another level save can record either change.
    s.world.save_records(Vec::new());
    s.world.flush_regions().unwrap();
    let old_wood = s.world.wood_to_string();
    let owned = World::parse_region_chunks(&s.world.region_chunks_to_string());
    let generation = s.world.save_generation();
    let block = s.world.get_block(P).unwrap();
    s.world.set_block(P, Block::AIR);
    s.world.set_block(P, block);
    s.world.set_sign_text(P, true, ["New", "", "", ""].map(String::from)).unwrap();
    s.author("data merge block 12 141 10 {allow_op_features:false}");
    s.world.unload_test_column(IVec2::ZERO);
    s.world.flush_regions().unwrap();
    drop(s);

    let mut reopened = Scene::new();
    reopened.world = open(false, Some(owned), generation);
    reopened.world.load_wood(&old_wood);
    reopened.world.load_test_column(IVec2::ZERO, 60);
    assert!(!reopened.world.sign_at(P).unwrap().1.allow_op_features());
    assert_eq!(reopened.world.sign_at(P).unwrap().1.front.lines[0], "New");
    assert!(!reopened.world.sign_at(P + 2 * IVec3::X).unwrap().1.allow_op_features());
    assert!(matches!(reopened.use_sign(), Some(Used::EditSign { front: true, .. })));
    assert!(!reopened.guest.has_sign_click());
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_flag_defaults_off_and_cannot_come_from_a_replica_or_an_ordinary_command() {
    let mut s = Scene::new();
    for level in [PermissionLevel::All, PermissionLevel::Moderators] {
        for line in [
            SIGN,
            r#"setblock 10 141 10 command_block{auto:1b,Command:"say no"}"#,
            r#"setblock 10 141 10 chest{Items:[{Slot:1b,id:"minecraft:diamond",count:5}]}"#,
            r#"setblock 10 141 10 lectern[has_book=true]{Book:{id:"minecraft:writable_book",count:1}}"#,
            "data merge block 10 141 10 {allow_op_features:true}",
            "execute run data merge block 10 141 10 {allow_op_features:true}",
        ] {
            assert!(!s.server().run(1, level, line).errors.is_empty());
        }
    }
    assert_eq!(s.world.get_block(P), Some(Block::AIR));
    s.author(&SIGN.replace("allow_op_features:true,", ""));
    assert!(!s.world.sign_at(P).unwrap().1.allow_op_features());
    assert!(matches!(s.use_sign(), Some(Used::SignUsed { .. })));
    let outputs = s.dispatch();
    let [Output::Title(GUEST, TitleChange::ActionBar(message))] = &outputs[..] else { panic!("{outputs:?}") };
    assert_eq!(message, "Click actions are disabled for this sign");
    assert_eq!(message.style_at(0).color, Some(RED));
    assert!(!s.guest.tags.has("first"));
    assert!(s.world.set_sign_text(P, true, Default::default()).is_err());
    s.author("data merge block 10 141 10 {allow_op_features:true}");
    let saved = s.world.wood_to_string();
    let near = s.world.wood_near(s.guest.player.pos, 10., 64 * 1024);
    let legacy = saved.split('|').filter(|s| !s.starts_with("sx:")).collect::<Vec<_>>().join("|");
    for copy in [&saved, &near, &legacy] {
        s.world.replace_wood(copy);
        assert!(!s.world.sign_at(P).unwrap().1.allow_op_features());
        s.use_sign();
        assert!(matches!(s.dispatch().as_slice(), [Output::Title(GUEST, _)]));
        assert!(!s.guest.tags.has("first"));
    }
    s.world.load_wood(&legacy);
    assert!(!s.world.sign_at(P).unwrap().1.allow_op_features());

    // A chunk can also have the newer blocks without any sign at all.
    // Stale entries loaded before that chunk cannot attach to a later
    // item placement at the old position.
    let mut empty = Scene::new();
    empty.world.load_wood(&saved);
    empty.world.set_block(P, s.world.get_block(P).unwrap());
    let entity = empty.world.sign_at(P).unwrap().1;
    assert!(!entity.allow_op_features() && !entity.front.has_message());
}

#[test]
fn only_valid_distinct_filtered_copies_survive_and_never_replace_the_raw_action() {
    let mut s = Scene::new();
    s.author(
        r#"setblock 10 141 10 oak_sign{allow_op_features:true,
        front_text:{messages:["Plain","","",""],filtered_messages:[
            {text:"Filtered",bold:true,click_event:{action:"run_command",command:"tag @s add hidden"}},"","",""
        ]},back_text:{messages:["Back ☃","","",""],filtered_messages:["Back ☃","","",""]}
    }"#,
    );
    assert!(!s.author("data get block 10 141 10 back_text").contains("filtered_messages"));
    assert!(s.author("data get block 10 141 10 back_text.messages[0]").contains("☃"));
    let saved = s.world.wood_to_string();
    let replica = s.world.wood_near(s.guest.player.pos, 10., 16 * 1024);
    for (data, local) in [(&replica, false), (&saved, true)] {
        if local {
            s.world.load_wood(data);
        } else {
            s.world.replace_wood(data);
        }
        let sign = s.world.sign_at(P).unwrap().1;
        assert_eq!(sign.allow_op_features(), local);
        assert_eq!(sign.front.lines[0], "Plain");
        assert!(s.author("data get block 10 141 10 back_text.messages[0]").contains("☃"));
        assert!(s.author("data get block 10 141 10 front_text.filtered_messages[0]").contains("Filtered"));
        assert!(matches!(s.use_sign(), Some(Used::EditSign { front: true, .. })));
        assert!(s.dispatch().is_empty());
        assert!(!s.guest.tags.has("hidden"));
    }
    for malformed in ["['only one']", "[{},'','','']"] {
        s.author(&format!("data merge block 10 141 10 {{front_text:{{filtered_messages:{malformed}}}}}"));
        assert!(!s.author("data get block 10 141 10 front_text").contains("filtered_messages"));
        assert_eq!(s.world.sign_at(P).unwrap().1.front.lines[0], "Plain");
    }
}

#[test]
fn signs_run_at_level_two_even_for_operators_and_never_accept_a_raw_source() {
    let mut s = Scene::new();
    s.guest.operator = true;
    s.author(
        r#"setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[
        {text:"admin",click_event:{action:"run_command",command:"tick freeze"}},
        {text:"nested",click_event:{action:"run_command",command:"execute run return run tick freeze"}},
        {text:"silent",click_event:{action:"run_command",command:"time set night"}},
        {text:"ok",click_event:{action:"run_command",command:"tag @s add okay"}}
    ]}}"#,
    );
    assert!(s.dispatch().is_empty());
    assert!(!s.guest.tags.has("okay"));
    s.use_sign();
    assert!(matches!(s.dispatch().as_slice(), [Output::SilentWorld(GUEST, _)]));
    assert!(s.guest.tags.has("okay"));
    assert!(!s.tick.frozen());
    assert!(s.server().run(1, PermissionLevel::Admins, "tick freeze").errors.is_empty());
    assert!(s.tick.frozen());
}

#[test]
fn an_action_cannot_be_retargeted_replayed_or_created_by_a_failed_use() {
    let mut s = Scene::new();
    s.author(SIGN);
    s.use_sign();
    s.north(false);
    s.dispatch();
    s.north(true);
    s.dispatch();
    assert!(!s.guest.tags.has("first") && !s.guest.tags.has("back"));
    s.use_sign();
    s.author(&SIGN.replace("add first", "add changed"));
    s.dispatch();
    assert!(!s.guest.tags.has("first") && !s.guest.tags.has("changed"));
    s.use_sign();
    s.guest.player.pos += DVec3::X * 30.0;
    s.dispatch();
    assert!(!s.guest.tags.has("changed"));
    s.north(true);
    s.use_sign();
    s.world.set_block(P, Block::AIR);
    s.author(SIGN);
    s.dispatch();
    assert!(!s.guest.tags.has("first"));
    let denied = UseContext { sneaking: false, others: &[], spare_block: true };
    assert!(s.guest.use_held(0, &mut s.world, &mut s.entities, &denied).unwrap().is_none());
    s.guest.inventory.offhand = Some(Stack::new(Item::DIAMOND, 1));
    let sneak = UseContext { sneaking: true, others: &[], spare_block: false };
    let _ = s.guest.use_held(0, &mut s.world, &mut s.entities, &sneak);
    assert!(!s.guest.has_sign_click());
    s.guest.set_mode(GameMode::Spectator);
    assert!(s.guest.use_held(0, &mut s.world, &mut s.entities, &sneak).is_err());
    assert!(!s.guest.has_sign_click());
    s.guest.set_mode(GameMode::Adventure);
    s.guest.inventory.offhand = None;
    assert!(matches!(s.use_sign(), Some(Used::SignUsed { .. })));
    s.dispatch();
    assert!(s.guest.tags.has("first"));
}

#[test]
fn the_sign_source_stays_in_its_level_and_keeps_its_original_lines_after_removal() {
    let mut s = Scene::in_dimension(Dimension::End);
    s.author(
        r#"setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[
        {text:"",click_event:{action:"run_command",command:"setblock ~ ~ ~ air"}},
        {text:"",click_event:{action:"run_command",command:"setblock ^ ^ ^1 stone"}},
        {text:"",click_event:{action:"run_command",command:"tag @s add done"}},""
    ]}}"#,
    );
    s.north(false);
    // A click on the back cannot activate the front.
    assert_eq!(s.use_sign(), Some(Used::EditSign { cell: P, front: false }));
    assert!(!s.guest.has_sign_click());
    s.north(true);
    s.use_sign();
    {
        // The player left the level before dispatch. Even a click for
        // which the destination isn't loaded is consumed.
        let mut server = s.server();
        server.player_levels = vec![(Dimension::End, true), (Dimension::Overworld, false)];
        server.run_sign_click(1);
    }
    assert!(!s.guest.has_sign_click());
    s.dispatch();
    assert!(s.world.sign_at(P).is_some() && !s.guest.tags.has("done"));
    s.use_sign();
    let mut elsewhere = Scene::new();
    {
        let mut server = s.server();
        server.dimension = Dimension::Overworld;
        server.player_levels = vec![(Dimension::Overworld, true), (Dimension::End, true)];
        server.levels.push(LevelRef {
            dimension: Dimension::Overworld,
            world: &mut elsewhere.world,
            entities: &mut elsewhere.entities,
        });
        server.run_sign_click(1);
    }
    assert!(s.guest.tags.has("done"));
    assert_eq!(s.world.get_block(P), Some(Block::AIR));
    assert_eq!(s.world.get_block(P + IVec3::Z), Some(Block::STONE));
    assert_eq!(elsewhere.world.get_block(P + IVec3::Z), Some(Block::AIR));
}

#[test]
fn hanging_and_wall_signs_use_the_faced_side_and_only_a_waxed_command_prevents_chaining() {
    let mut s = Scene::new();
    for name in ["oak_hanging_sign", "birch_wall_hanging_sign", "spruce_wall_sign"] {
        let cmd = SIGN.replace("oak_sign", name).replace("setblock ~1 ~ ~ stone", "tag @s add third");
        s.author(&format!("{cmd} strict"));
        s.guest.tags = Default::default();
        s.guest.inventory = Default::default();
        let target = P.as_dvec3() + DVec3::new(0.5, 0.4, 0.5);
        aim(&mut s.guest, target - 2.5 * DVec3::Z, target);
        assert!(matches!(s.use_sign(), Some(Used::SignUsed { .. })));
        s.dispatch();
        assert!(s.guest.tags.has("first") && !s.guest.tags.has("back"), "{name}");
        aim(&mut s.guest, target + 2.5 * DVec3::Z, target);
        s.use_sign();
        s.dispatch();
        assert!(s.guest.tags.has("back"), "{name}");
    }
    let cmd = SIGN.replace("oak_sign", "oak_hanging_sign").replace("setblock ~1 ~ ~ stone", "tag @s add third");
    s.world.set_block(P - IVec3::Y, Block::AIR);
    s.world.set_block(P + IVec3::Y, Block::STONE);
    s.author(&format!("{cmd} strict"));
    let item = Item::from_block(Block::from_name("oak_hanging_sign").unwrap());
    s.guest.inventory.slots[0] = Some(Stack::new(item, 2));
    let point = P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    aim(&mut s.guest, point + DVec3::new(0.0, -2.0, -0.1), point);
    assert!(matches!(s.use_sign(), Some(Used::Placed(_))));
    assert!(!s.guest.has_sign_click());
    assert!(s.world.sign_at(P - IVec3::Y).unwrap().0.hanging());
    s.world.set_block(P - IVec3::Y, Block::AIR);
    s.author("data merge block 10 141 10 {is_waxed:true}");
    assert_eq!(s.use_sign(), Some(Used::SignUsed { cell: P, waxed: true, hanging: true }));
    assert!(s.guest.has_sign_click());
    assert_eq!(s.world.get_block(P - IVec3::Y), Some(Block::AIR));
}

#[test]
fn editor_uses_root_styles_and_replaces_children_and_filtered_text_with_literals() {
    let mut s = Scene::new();
    s.author(r#"setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[
        {text:"",color:"green",extra:[{text:"Child",color:"red",bold:true,click_event:{action:"run_command",command:"tag @s add bad"}}]},
        {text:"",italic:true,hover_event:{action:"show_text",value:{selector:"@s"}}},
        {text:"Leave",extra:[{text:" alone",underlined:true}]},
        {text:"Suggestion",click_event:{action:"suggest_command",command:"/tag @s add bad"}}
    ],filtered_messages:["old","2","3","4"]},back_text:{messages:[{translate:"test.key"},"","",""]}}"#);
    let side = &s.world.sign_at(P).unwrap().1.front;
    assert_eq!(side.line_text(0).style_at(0).color, Some(RED));
    assert!(side.editable());
    assert_eq!(s.use_sign(), Some(Used::EditSign { cell: P, front: true }));
    assert!(!s.guest.has_sign_click());
    let forged = r#"{"text":"command","click_event":{"action":"run_command","command":"/tag @s add bad"}}"#;
    let lines = ["Root", "Now visible", "Leave alone", forged].map(String::from);
    assert!(s.host.edit_sign(&mut s.world, P, true, lines.clone()).is_err());
    assert!(s.guest.edit_sign(&mut s.world, P, false, lines.clone()).is_err());
    s.guest.edit_sign(&mut s.world, P, true, lines.clone()).unwrap();
    assert!(s.guest.edit_sign(&mut s.world, P, true, lines.clone()).is_err());
    let side = &s.world.sign_at(P).unwrap().1.front;
    assert_eq!(side.lines, lines);
    let root = side.line_text(0);
    assert_eq!(root.style_at(0).color, Some(GREEN));
    assert_eq!(root.style_at(0).bold, None);
    assert!(root.style_at(0).click.is_none());
    assert_eq!(side.line_text(1).style_at(0).italic, Some(true));
    assert!(!side.line_text(2).is_styled());
    assert!(s.author("data get block 10 141 10 front_text.messages[1].hover_event.value.selector").contains("@s"));
    assert!(!s.author("data get block 10 141 10 front_text").contains("filtered_messages"));
    assert!(matches!(s.use_sign(), Some(Used::EditSign { front: true, .. })));
    assert!(s.dispatch().is_empty() && !s.guest.tags.has("bad"));
    s.north(false);
    assert!(s.use_sign().is_none(), "a translation root is not editable");
}

#[test]
fn a_player_cannot_retain_an_editor_after_an_operator_change_removal_or_departure() {
    let mut s = Scene::new();
    s.author("setblock 10 141 10 oak_sign");
    assert!(s.guest.edit_sign(&mut s.world, P, true, Default::default()).is_err());
    assert!(matches!(s.use_sign(), Some(Used::EditSign { front: true, .. })));
    assert!(!s.host.open_sign_for_edit(&mut s.world, P, false));
    s.author("data merge block 10 141 10 {front_text:{messages:['admin','','','']}}");
    assert!(s.guest.edit_sign(&mut s.world, P, true, Default::default()).is_err());
    assert_eq!(s.world.sign_at(P).unwrap().1.front.lines[0], "admin");
    s.use_sign();
    s.world.set_block(P, Block::AIR);
    s.author("setblock 10 141 10 oak_sign");
    assert!(s.guest.edit_sign(&mut s.world, P, true, Default::default()).is_err());
    s.use_sign();
    s.guest.player.pos.x += 30.0;
    s.world.retain_sign_editors(|_, p| s.guest.can_keep_editing_sign(p));
    s.north(true);
    assert!(s.guest.edit_sign(&mut s.world, P, true, Default::default()).is_err());
    assert!(s.host.open_sign_for_edit(&mut s.world, P, false));
    s.guest.inventory.slots[0] = Some(Stack::new(Item::HONEYCOMB, 1));
    assert!(s.use_sign().is_none());
    assert!(!s.world.sign_at(P).unwrap().1.waxed);
    s.world.retain_sign_editors(|_, _| false);
    assert_eq!(s.use_sign(), Some(Used::Waxed { cell: P }));
    assert!(s.host.edit_sign(&mut s.world, P, false, Default::default()).is_err());
}

#[test]
fn both_a_successful_applicator_and_a_waxed_use_execute_actions() {
    let mut s = Scene::new();
    s.author(SIGN);
    let red = DyeColor::Red.dye();
    s.guest.inventory.slots[0] = Some(Stack::new(red, 2));
    assert_eq!(s.use_sign(), Some(Used::SignInked { cell: P, item: red }));
    s.dispatch();
    assert_eq!(s.world.sign_at(P).unwrap().1.front.color, DyeColor::Red);
    s.guest.inventory.slots[0] = Some(Stack::new(Item::HONEYCOMB, 2));
    assert_eq!(s.use_sign(), Some(Used::Waxed { cell: P }));
    s.dispatch();
    s.guest.inventory.slots[0] = Some(Stack::new(Item::GLOW_INK_SAC, 2));
    assert_eq!(s.use_sign(), Some(Used::SignUsed { cell: P, waxed: true, hanging: false }));
    s.dispatch();
    let sign = s.world.sign_at(P).unwrap().1;
    assert!(!sign.front.glowing && sign.waxed);
    assert_eq!(s.guest.inventory.get(0).unwrap().count, 2);
    let count: u8 = s
        .guest
        .inventory
        .slots
        .iter()
        .flatten()
        .filter(|stack| stack.item == Item::DIAMOND)
        .map(|stack| stack.count)
        .sum();
    assert_eq!(count, 6);
    assert!(s.author("data get block 10 141 10 front_text.filtered_messages[0]").contains("safe"));
}

#[test]
fn custom_and_dialog_events_are_server_actions_but_suggestions_are_inert() {
    let mut s = Scene::new();
    s.author(
        r#"setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[
        [{text:"Click",click_event:{action:"custom",id:"demo:login",payload:{page:7}}}," remainder"],
        {text:"",click_event:{action:"show_dialog",dialog:{type:"minecraft:notice",title:"Welcome"}}},
        {text:"",click_event:{action:"custom",id:"raw",payload:"123"}},
        {text:"",click_event:{action:"suggest_command",command:"/tag @s add bad"}}
    ]}}"#,
    );
    s.use_sign();
    let out = s.dispatch();
    assert_eq!(out[0], Output::SignCustom("Bo".into(), "demo:login".into(), Some(json!({"page":7}))));
    assert!(matches!(out[1], Output::Dialog(GUEST, Some(_))), "{out:?}");
    assert_eq!(out[2], Output::SignCustom("Bo".into(), "minecraft:raw".into(), Some(json!("123"))));
    assert_eq!(out.len(), 3);
    assert!(!s.guest.tags.has("bad"));
}

#[test]
fn command_mounts_and_same_state_replacement_preserve_only_the_new_data() {
    let mut s = Scene::new();
    s.author(SIGN);
    s.author("setblock 10 141 10 oak_sign{is_waxed:true}");
    let entity = s.world.sign_at(P).unwrap().1;
    assert!(entity.waxed && !entity.allow_op_features());
    assert!(!entity.front.has_message());
    assert_eq!(s.use_sign(), Some(Used::SignUsed { cell: P, waxed: true, hanging: false }));
    assert!(!s.guest.has_sign_click());
    for (name, mount) in [
        ("spruce_wall_sign[facing=west]", Mount::Wall { facing: Facing::West }),
        ("birch_wall_hanging_sign[facing=south]", Mount::WallHanging { facing: Facing::South }),
        ("bamboo_hanging_sign[rotation=11,attached=true]", Mount::Hanging { rotation: 11, attached: true }),
        ("oak_sign[rotation=5]", Mount::Standing { rotation: 5 }),
    ] {
        s.author(&format!("setblock 10 141 10 {name}{{is_waxed:true}} strict"));
        assert_eq!(s.world.sign_at(P).unwrap().0.mount, mount, "{name}");
        assert!(s.world.sign_at(P).unwrap().1.waxed);
    }
    s.world.set_block(P, Block::WATER);
    s.author(SIGN);
    assert!(s.world.sign_at(P).unwrap().1.allow_op_features());
    s.author("setblock 10 141 10 oak_sign[rotation=4,waterlogged=true] strict");
    assert!(s.world.sign_at(P).unwrap().0.wet);
    assert!(s.world.sign_at(P).unwrap().1.allow_op_features());
    s.author("setblock 10 141 10 spruce_sign strict");
    let sign = s.world.sign_at(P).unwrap().1;
    assert!(!sign.allow_op_features() && sign.front.editable() && sign.front.lines[1].is_empty());
}

#[test]
fn neither_custom_item_data_nor_typed_snbt_can_produce_a_privileged_sign() {
    let mut s = Scene::new();
    let data = SIGN.split_once("oak_sign").unwrap().1;
    let item = Item::from_block(Block::from_name("oak_sign").unwrap());
    s.guest.inventory.slots[0] = Some(with_extra(Stack::new(item, 1), |extra| extra.custom_data = Some(data.into())));
    let below = P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    aim(&mut s.guest, below + DVec3::new(0., 2., -1.), below);
    s.guest.place_held(0, &mut s.world, &[]).unwrap();
    assert!(!s.world.sign_at(P).unwrap().1.allow_op_features());
    assert!(!s.world.sign_at(P).unwrap().1.front.has_message());
    s.guest.edit_sign(&mut s.world, P, true, [data.into(), "".into(), "".into(), "".into()]).unwrap();
    s.author("data merge block 10 141 10 {allow_op_features:true}");
    s.north(true);
    assert!(matches!(s.use_sign(), Some(Used::EditSign { .. })));
    assert!(!s.guest.has_sign_click());
    assert!(s.dispatch().is_empty() && !s.guest.tags.has("first"));
}
