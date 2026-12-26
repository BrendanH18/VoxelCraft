//! Map-making entities through the command dispatcher, ordinary input,
//! disk records and the existing LAN extras channel.
use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{DVec3, IVec3, Vec3};
use voxelcraft::agent::command::Command;
use voxelcraft::agent::{Agent, PermissionLevel};
use voxelcraft::commands::{self, LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::display::{Action, Alignment, Billboard, Display, Kind, Picture};
use voxelcraft::entity::targets::Key;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::resource_pack::models::DisplayContext;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::combat::{Outcome, Target};
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::waypoints::player_uuid;
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150., 8.5);
const USE: UseContext<'static> = UseContext { sneaking: false, others: &[], spare_block: false };

struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    board: Scoreboard,
    ada: PlayerSession,
    ben: PlayerSession,
}

impl Game {
    fn new() -> Self {
        let mut chunks = rustc_hash::FxHashMap::default();
        chunks.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), chunks, 2);
        for _ in 0..10_000 {
            world.update(FEET);
            if world.is_loaded(FEET.floor().as_ivec3()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(world.is_loaded(FEET.floor().as_ivec3()));
        let player = |id| {
            let mut s = PlayerSession::new(id, FEET);
            s.player.yaw = 0.;
            s.player.pitch = 0.;
            s
        };
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            board: Scoreboard::default(),
            ada: player(PlayerId::HOST),
            ben: player(PlayerId(1)),
        }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players = vec![
            PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.ada },
            PlayerRef { name: "Ben".into(), selected: 0, session: &mut self.ben },
        ];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.scoreboard = Some(&mut self.board);
        server.run(0, PermissionLevel::Owners, line)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert!(reply.errors.is_empty(), "command failed with {} errors", reply.errors.len());
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn fails(&mut self, line: &str) {
        let reply = self.run(line);
        assert!(!reply.errors.is_empty(), "expected a command error");
    }

    fn display(&self, i: usize) -> &Display {
        self.entities.displays[i].display().unwrap()
    }

    fn reload(&mut self) {
        let mut props = BTreeMap::new();
        self.entities.save_props(&mut props);
        self.entities = Entities::new(1);
        self.entities.load_props(&props);
    }
}

#[test]
fn the_documented_small_map_works_end_to_end() {
    let record = include_str!("../docs/verification/2026-12-24-v1.15-display-entities.md");
    let mut examples = record.split("```mcfunction").skip(1).map(|s| s.split("```").next().unwrap().trim());
    let mut g = Game::new();
    g.ada.player.yaw = std::f32::consts::FRAC_PI_2;
    for cmd in examples.next().unwrap().lines() {
        g.ok(cmd.strip_prefix('/').unwrap());
    }
    assert_eq!(g.entities.displays.len(), 5);
    let used = g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert_eq!(used.used, Used::Interaction { response: true });
    for cmd in examples.next().unwrap().lines() {
        g.ok(cmd.strip_prefix('/').unwrap());
    }
    assert!(g.ada.tags.has("opened"));
    assert_eq!(g.entities.displays[3].interaction().unwrap().interaction, None);
    assert!(g.ok("data get entity @e[type=marker,tag=vault,limit=1] data.stage").ends_with(": 1"));
    assert_eq!(g.display(1).at(0.).transformation.translation, Vec3::ZERO);
    assert_eq!(g.display(1).at(10.).transformation.translation, Vec3::Y * 0.5);
    assert_eq!(g.display(1).at(20.).transformation.translation, Vec3::Y);
}

#[test]
fn command_names_defaults_tags_uuid_selection_and_removal() {
    let mut g = Game::new();
    for (i, (kind, name)) in Kind::ALL
        .into_iter()
        .zip(["Block Display", "Item Display", "Text Display", "Interaction", "Marker"])
        .enumerate()
    {
        let id = kind.id();
        let cmd = format!("summon minecraft:{id} ~ ~ ~");
        assert!(commands::parses(&cmd, &[]));
        assert_eq!(g.ok(&cmd), format!("Summoned new {name}"));
        let e = &g.entities.displays[i];
        assert_eq!((e.kind(), e.pos), (kind, FEET));
        let uuid = e.uuid;
        assert!(uuid.is_some());
        assert_eq!(g.entities.find_uuid(uuid), Some(Key::Display(i)));
        assert_eq!(g.entities.target_type(Key::Display(i)), id);
        g.ok(&format!("tag {uuid} add map"));
        assert!(g.entities.displays[i].tags.has("map"));
        g.ok(&format!("tag @e[type=minecraft:{id},tag=map] add selected"));
        assert!(g.entities.displays[i].tags.has("selected"));
    }
    assert!(matches!(g.display(0).picture, Picture::Block(Block::AIR)));
    assert!(matches!(g.display(1).picture, Picture::Item(None, DisplayContext::None)));
    let Picture::Text(t) = &g.display(2).picture else { panic!() };
    assert_eq!((t.line_width, t.alignment, t.text.as_str()), (200, Alignment::Center, ""));
    assert_eq!((g.display(2).appearance.background, g.display(2).appearance.text_opacity), (0x40000000, -1));
    let box_ = g.entities.displays[3].interaction().unwrap();
    assert_eq!((box_.width, box_.height, box_.response), (1., 1., false));
    assert_eq!(g.entities.displays[4].placement().aabb, (FEET, FEET));
    g.fails("summon marker 40000000 0 0");
    g.fails("summon example:block_display");
    g.ok("kill @e[tag=selected]");
    assert!(g.entities.displays.is_empty());
    for root in ["/summon ", "/execute summon "] {
        let (_, names) =
            commands::suggestions_with(root, &[], &Default::default(), PermissionLevel::Owners, false).unwrap();
        for kind in Kind::ALL {
            assert!(names.iter().any(|name| name == kind.id()), "{root}{}", kind.id());
        }
    }
}

#[test]
fn marker_data_and_execute_summon_keep_their_identity() {
    let mut g = Game::new();
    g.ok(r#"summon marker 1.5 151 9.5 {UUID:[I;1,2,3,4],Pos:[4d,4d,4d],Tags:["key"],CustomName:"Vault",data:{stage:4,keys:[I;7,5]}}"#);
    let uuid = g.entities.displays[0].uuid;
    assert_eq!(uuid.ints(), [1, 2, 3, 4]);
    assert_eq!(g.entities.displays[0].pos, DVec3::new(1.5, 151., 9.5));
    g.fails("summon item_display ~ ~ ~ {UUID:[I;1,2,3,4]}");
    assert_eq!(g.entities.displays.len(), 1);
    g.ok("execute positioned 4 151 5 summon minecraft:marker run tag @s add second");
    assert_eq!(g.entities.displays[1].pos, DVec3::new(4.5, 151., 5.5));
    g.ok("data modify entity @e[tag=second,limit=1] data set from entity @e[tag=key,limit=1] data");
    g.ok("data merge entity @e[type=marker,name=Vault,limit=1] {data:{stage:6},UUID:[I;7,8,9,10]}");
    assert_eq!(g.entities.displays[0].uuid, uuid);
    g.ok("tag @e[type=marker,nbt={data:{stage:6}}] add next");
    assert!(g.entities.displays[0].tags.has("next"));
    assert!(!g.entities.displays[1].tags.has("next"));
    g.ok("tp @e[tag=second] 7.5 152 9.5 42 25");
    g.reload();
    assert_eq!(g.entities.displays[1].rotation, [42., 25.]);
    assert_eq!(g.entities.displays[1].pos, DVec3::new(7.5, 152., 9.5));
    assert!(g.ok(&format!("data get entity {uuid} data.stage")).ends_with(": 6"));
    assert!(g.ok("data get entity @e[tag=second,limit=1] data.stage").ends_with(": 4"));
    assert!(g.ok("data get entity @e[tag=next,limit=1] data.keys[1]").ends_with(": 5"));
    g.ok("kill @e[tag=next]");
    assert_eq!(g.entities.displays.len(), 1);
    assert!(g.entities.displays[0].tags.has("second"));
}

#[test]
fn scores_and_team_colours_belong_to_the_uuid_and_text_takes_a_snapshot_of_the_score() {
    let mut g = Game::new();
    g.ok("summon marker");
    g.ok("summon item_display ~ ~ ~ {Glowing:true,item:{id:'minecraft:diamond'}}");
    let uuid = g.entities.displays[1].uuid;
    g.ok("scoreboard objectives add ticket dummy");
    g.ok("scoreboard players set @e[type=item_display] ticket 12");
    g.ok("team add gold");
    g.ok("team modify gold color gold");
    g.ok("team join gold @e[type=item_display]");
    assert_eq!(g.board.score(&uuid.to_string(), "ticket").unwrap().value, 12);
    g.ok("summon text_display ~ ~ ~ {text:{score:{name:'@e[type=item_display,limit=1]',objective:'ticket'}}}");
    g.ok("scoreboard players add @e[type=item_display] ticket 1");
    g.ok("kill @e[type=marker]");
    g.reload();
    g.ok("tag @e[scores={ticket=13}] add winner");
    assert!(g.entities.displays[0].tags.has("winner"));
    let Picture::Text(t) = &g.display(1).picture else { panic!() };
    assert_eq!(t.text.as_str(), "12");
    g.entities.set_outline_colors(g.board.entity_outline_colors());
    let mesh = g.entities.mesh(&g.world.maps, FEET, Vec3::X, 64., 0., 0.);
    assert_eq!(mesh.outlined_models().collect::<Vec<_>>(), [(0, [255, 170, 0])]);
}

#[test]
fn block_state_and_item_stack_are_live_command_data() {
    let mut g = Game::new();
    g.ok(r#"summon block_display ~ ~ ~ {block_state:{id:"minecraft:furnace",properties:{lit:"true",facing:"west"}},brightness:{sky:3,block:14},billboard:"vertical",teleport_duration:120}"#);
    assert!(matches!(g.display(0).picture, Picture::Block(b) if b == Block::LIT_FURNACE.with_facing(Facing::West)));
    assert_eq!(g.display(0).brightness, Some([3, 14]));
    assert_eq!((g.display(0).billboard, g.display(0).teleport_duration), (Billboard::Vertical, 59));
    assert!(g.ok("data get entity @e[type=block_display,limit=1] block_state.properties.facing").ends_with("\"west\""));
    g.ok("data remove entity @e[type=block_display,limit=1] brightness");
    g.ok(r#"data modify entity @e[type=block_display,limit=1] block_state set value "minecraft:glowstone""#);
    g.ok(r#"summon item_display 5 151 5 {item:{id:"minecraft:apple",count:3},item_display:"fixed"}"#);
    assert!(
        matches!(g.display(1).picture, Picture::Item(Some(s), DisplayContext::Fixed) if s == Stack::new(Item::APPLE, 3))
    );
    g.ok("item replace entity @e[type=item_display] contents with diamond 5");
    g.fails("item replace entity @e[type=block_display] contents with apple 2");
    assert!(g.ok("data get entity @e[type=item_display,limit=1] item.count").ends_with(": 5"));
    g.reload();
    assert_eq!(g.display(0).brightness, None);
    assert!(matches!(g.display(0).picture, Picture::Block(Block::GLOWSTONE)));
    assert!(
        matches!(g.display(1).picture, Picture::Item(Some(s), DisplayContext::Fixed) if s == Stack::new(Item::DIAMOND, 5))
    );
    g.ok("data remove entity @e[type=item_display,limit=1] item");
    assert_eq!(g.entities.displays[1].slot(), Some(None));
    g.ok("item replace entity @e[type=item_display] contents with apple");
    assert_eq!(g.entities.displays[1].slot(), Some(Some(Stack::new(Item::APPLE, 1))));
}

#[test]
fn styled_text_resolves_once_and_survives_data_edits_and_a_reload() {
    let mut g = Game::new();
    g.ok(r#"summon text_display ~ ~ ~ {text:{text:"Look ",color:"gold",bold:true,extra:[{selector:"@a[name=Ada]"}]},alignment:"right",line_width:27,shadow:true,see_through:true,billboard:"center",text_opacity:-35b,background:16777216}"#);
    let check = |d: &Display| {
        let Picture::Text(t) = &d.picture else { panic!() };
        assert_eq!(t.text.as_str(), "Look Ada");
        assert!(t.text.spans().next().unwrap().style.is_bold());
        assert_eq!((t.line_width, t.alignment, t.shadow, t.see_through), (27, Alignment::Right, true, true));
        assert_eq!(d.billboard, Billboard::Center);
        assert_eq!((d.appearance.text_opacity, d.appearance.background), (-35, 16777216));
    };
    check(g.display(0));
    g.ok("data merge entity @e[type=text_display,limit=1] {width:5f,height:2f}");
    check(g.display(0));
    g.reload();
    check(g.display(0));
    g.ok(r#"data modify entity @e[type=text_display,limit=1] text set value {selector:"@s"}"#);
    let Picture::Text(t) = &g.display(0).picture else { panic!() };
    assert_eq!(t.text.as_str(), "Text Display");
}

#[test]
fn the_display_can_resolve_its_new_name_and_a_single_styled_line_can_be_edited_in_place() {
    let mut g = Game::new();
    g.ok(r#"summon text_display ~ ~ ~ {CustomName:"Shop",Tags:[sign],text:{selector:"@s[tag=sign]"}}"#);
    let Picture::Text(t) = &g.display(0).picture else { panic!() };
    assert_eq!(t.text.as_str(), "Shop");
    g.ok(r#"data modify entity @e[tag=sign,limit=1] text set value {text:"Enter",color:"gold"}"#);
    assert!(g.ok("data get entity @e[tag=sign,limit=1] text.text").ends_with("\"Enter\""));
    g.ok(r#"data modify entity @e[tag=sign,limit=1] text.text set value "Exit""#);
    g.reload();
    let Picture::Text(t) = &g.display(0).picture else { panic!() };
    assert_eq!(t.text.as_str(), "Exit");
    assert!(t.text.is_styled());
}

#[test]
fn transformations_and_teleports_interpolate_on_lan_but_save_the_destination() {
    let mut g = Game::new();
    g.ok(r#"summon block_display ~ ~ ~ {block_state:"minecraft:stone",interpolation_duration:8,teleport_duration:6,Rotation:[170f,0f],data:{server_only:"secret"}}"#);
    g.ok("data merge entity @e[type=block_display,limit=1] {start_interpolation:-2,transformation:{translation:[4f,0f,-2f],scale:[3f,1f,1f],left_rotation:{angle:1.5707964f,axis:[0f,1f,0f]}},shadow_radius:4f}");
    let midway = g.display(0).at(0.);
    assert_eq!(midway.transformation.translation, Vec3::new(1., 0., -0.5));
    assert_eq!(midway.transformation.scale, Vec3::new(1.5, 1., 1.));
    assert_eq!(midway.shadow_radius, 1.);
    assert!(midway.transformation.left.angle_between(glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_8)) < 1e-3);
    g.ok("tp @e[type=block_display] 14.5 150 8.5 -170 0");
    let end = DVec3::new(14.5, 150., 8.5);
    assert_eq!(g.entities.displays[0].pos, end);
    assert_eq!(g.entities.displays[0].location(0.5), (FEET + DVec3::X * 0.5, [170. + 20. / 12., 0.]));
    g.ok("summon marker ~ ~ ~ {data:{server_only:1}}");
    g.ok("summon interaction ~ ~ ~ {width:4f,response:true,attack:{player:[I;1,2,3,4],timestamp:9L}}");
    g.ok("summon text_display 31.5 150 31.5");
    let extras = g.entities.replica_extras(FEET, 32.);
    let wire = extras.to_string();
    assert!(!wire.contains("server_only") && !wire.contains("attack") && !wire.contains("marker"));
    let mut guest = Entities::new(2);
    guest.apply_replica_extras(&extras);
    assert_eq!(guest.displays.len(), 2);
    // The interaction at the guest's feet precedes the moving block's destination.
    let interaction = guest.displays[0].interaction().unwrap();
    assert_eq!((interaction.width, interaction.response, interaction.attack), (4., true, None));
    assert_eq!(guest.displays[1].uuid, g.entities.displays[0].uuid);
    assert_eq!(guest.displays[1].location(0.5), g.entities.displays[0].location(0.5));
    assert_eq!(guest.displays[1].display().unwrap().at(0.), midway);
    guest.apply_replica_extras(&serde_json::json!({"displays":["{id:marker}",false,"{"]}));
    assert!(guest.displays.is_empty());
    g.reload();
    assert_eq!(g.entities.displays[0].location(0.).0, end);
    assert_eq!(g.display(0).at(0.).transformation.translation, Vec3::new(4., 0., -2.));
    assert_eq!(g.entities.displays[2].interaction().unwrap().attack.unwrap().timestamp, 9);
    assert!(g.ok("data get entity @e[type=block_display,limit=1] data.server_only").contains("secret"));
    g.fails("data get entity @e[type=block_display,limit=1] start_interpolation");
}

#[test]
fn attack_and_use_remember_different_players_and_drive_execute_on_after_reload() {
    let mut g = Game::new();
    g.ok("summon interaction 10.5 150 8.5 {width:1.5f,height:2f}");
    g.world.maps.game_ticks = 57;
    let hit = g.ada.attack_in(0, &mut g.world, &mut g.entities, false).unwrap();
    assert!(matches!(hit, Outcome::Hit { target: Target::Interaction { response: false, .. }, hurt: false, .. }));
    assert!(hit.sounds().is_empty());
    g.world.maps.game_ticks = 172;
    let used = g.ben.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert_eq!(used.used, Used::Interaction { response: false });
    g.reload();
    let i = g.entities.displays[0].interaction().unwrap();
    assert_eq!(i.attack, Some(Action { player: player_uuid("Ada"), timestamp: 57 }));
    assert_eq!(i.interaction, Some(Action { player: player_uuid("Ben"), timestamp: 172 }));
    g.ok("execute as @e[type=interaction] on attacker run tag @s add attacked");
    g.ok("execute as @e[type=interaction] on target run tag @s add tried");
    assert!(g.ada.tags.has("attacked") && !g.ada.tags.has("tried"));
    assert!(g.ben.tags.has("tried") && !g.ben.tags.has("attacked"));
    assert!(g.ok("data get entity @e[type=interaction,limit=1] interaction.timestamp").ends_with("172L"));
    g.ok("data remove entity @e[type=interaction,limit=1] attack");
    assert!(g.entities.displays[0].interaction().unwrap().attack.is_none());
    assert!(g.entities.displays[0].interaction().unwrap().interaction.is_some());
    g.ok("data merge entity @e[type=interaction,limit=1] {response:true}");
    let hit = g.ada.attack(0, &g.world, &mut g.entities, false).unwrap();
    assert!(matches!(hit, Outcome::Hit { target: Target::Interaction { response: true, .. }, hurt: false, .. }));
    assert_eq!(hit.sounds(), [voxelcraft::knockback::AttackSound::NoDamage]);
    let used = g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert_eq!(used.used, Used::Interaction { response: true });
}

#[test]
fn the_nearest_hit_box_intercepts_actions_but_walls_reach_and_spectator_still_apply() {
    let mut g = Game::new();
    for kind in ["marker", "item_display", "block_display", "text_display"] {
        g.ok(&format!("summon {kind} 9 151 8.5 {{width:4f,height:4f}}"));
    }
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), None);
    g.ok("summon interaction 20 150 8.5 {height:2f}");
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), None);
    g.ok("summon interaction 11 150 8.5 {height:2f}");
    g.ok("summon interaction 10.5 150 8.5 {height:2f,Tags:[near]}");
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), Some(6));
    assert!(g.world.set_block(IVec3::new(11, 151, 8), Block::STONE));
    g.ada.inventory.add(Item::from(Block::DIRT), 3);
    assert!(g.ada.tick_mining(0, &mut g.world, &mut g.entities, &g.rules).is_err());
    assert!(g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().is_some());
    assert_eq!(g.ada.inventory.get(0).unwrap().count, 3);
    assert_eq!(g.world.get_block(IVec3::new(10, 151, 8)), Some(Block::AIR));
    assert!(g.entities.displays[6].interaction().unwrap().interaction.is_some());
    assert!(g.world.set_block(IVec3::new(9, 151, 8), Block::STONE));
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), None);
    assert!(g.world.set_block(IVec3::new(9, 151, 8), Block::AIR));
    g.ada.mode = GameMode::Spectator;
    assert!(g.ada.attack(0, &g.world, &mut g.entities, false).is_err());
    assert!(g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).is_err());
    assert!(g.entities.displays[6].interaction().unwrap().attack.is_none());
}

#[test]
fn a_box_beyond_entity_reach_still_masks_a_chest_but_allows_air_use() {
    use voxelcraft::session::interact::InteractionPick;
    let mut g = Game::new();
    let chest = IVec3::new(12, 151, 8);
    g.ada.mode = GameMode::Survival;
    assert!(g.world.set_block(chest, Block::CHEST));
    g.ok("summon interaction 12.2 150 8.5 {height:2f}");
    assert_eq!(g.ada.block_target_with(&g.world, 0).unwrap().0, chest);
    assert_eq!(g.ada.interaction_pick(&g.world, &g.entities, 0), InteractionPick::Blocked);
    assert_eq!(g.ada.use_held(0, &mut g.world, &mut g.entities, &USE), Ok(None));
    assert!(g.ada.tick_mining(0, &mut g.world, &mut g.entities, &g.rules).is_err());
    // An item's ordinary air use still runs in either hand.
    g.ada.inventory.offhand = Some(Stack::new(Item::WRITABLE_BOOK, 1));
    let book = g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert!(book.off_hand && matches!(book.used, Used::OpenBook { .. }));
    assert!(g.entities.displays[0].interaction().unwrap().interaction.is_none());
    assert_eq!(g.ada.block_target_with(&g.world, 0).unwrap().0, chest);
    g.ada.player.pos.x += 0.3;
    let hit = g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert!(matches!(hit.used, Used::Interaction { .. }));
}

#[test]
fn a_nearer_player_blocks_both_clicks_on_a_box_only_while_in_the_way() {
    use voxelcraft::entity::model::PlayerPose;
    let mut g = Game::new();
    g.ok("summon interaction 11 150 8.5 {height:2f,response:true}");
    g.ben.player.pos = FEET + DVec3::X;
    let cover = g.entities.interaction_cover(&g.ada, [&g.ada, &g.ben].into_iter());
    assert!(cover.is_some());
    g.entities.with_interaction_cover(cover, |entities| {
        assert_eq!(g.ada.use_held(0, &mut g.world, entities, &USE), Ok(None));
        assert!(matches!(g.ada.attack(0, &g.world, entities, false), Ok(Outcome::Missed { .. })));
        let box_ = entities.displays[0].interaction().unwrap();
        assert_eq!((box_.interaction, box_.attack), (None, None));
    });
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), Some(0));
    g.ben.mode = GameMode::Spectator;
    assert!(g.entities.interaction_cover(&g.ada, std::iter::once(&g.ben)).is_none());
    g.ben.mode = GameMode::Survival;
    g.ben.player.pose = PlayerPose::Crouching;
    let cover = g.entities.interaction_cover(&g.ada, std::iter::once(&g.ben));
    assert!(cover.is_none());
    g.entities.with_interaction_cover(cover, |entities| {
        let hit = g.ada.use_held(0, &mut g.world, entities, &USE).unwrap().unwrap();
        assert!(matches!(hit.used, Used::Interaction { response: true }));
    });
}

#[test]
fn a_light_blocks_the_interaction_only_for_the_hand_that_can_pick_it() {
    let mut g = Game::new();
    let p = IVec3::new(9, 151, 8);
    g.ok("summon interaction 10.5 150 8.5 {height:2f}");
    assert!(g.world.set_block(p, Block::LIGHT));
    g.ada.inventory.slots[2] = Some(Stack::new(Item::from_block(Block::LIGHT), 1));
    assert_eq!(g.ada.interaction_target_with(&g.world, &g.entities, 0), Some(0));
    assert_eq!(g.ada.interaction_target_with(&g.world, &g.entities, 2), None);
    assert_eq!(g.ada.block_target_with(&g.world, 2).unwrap().0, p);
    assert!(g.entities.displays[0].interaction().unwrap().interaction.is_none());
    let hit = g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert!(matches!(hit.used, Used::Interaction { .. }));
}

#[test]
fn a_rider_can_operate_a_box_beyond_its_cart_but_a_nearer_cart_blocks_it() {
    use voxelcraft::entity::minecart::CartKind;
    let mut g = Game::new();
    g.ok("summon interaction 10.5 150 8.5 {height:2f}");
    let cart = g.entities.spawn_cart(CartKind::Rideable, DVec3::new(9., 151.25, 8.5));
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), None);
    g.ada.player.vehicle = Some(cart);
    assert_eq!(g.ada.interaction_target(&g.world, &g.entities), Some(0));
    let hit = g.ada.attack(0, &g.world, &mut g.entities, false).unwrap();
    assert!(matches!(hit, Outcome::Hit { target: Target::Interaction { .. }, .. }));
    assert_eq!(g.entities.displays[0].interaction().unwrap().attack.unwrap().player, player_uuid("Ada"));
}

#[test]
fn a_cooling_hand_passes_to_the_other_hand_and_never_to_the_block_behind_the_box() {
    let mut g = Game::new();
    g.ok("summon interaction 10.5 150 8.5 {height:2f,response:true}");
    assert!(g.world.set_block(IVec3::new(11, 151, 8), Block::CHEST));
    g.ada.inventory.add(Item::ENDER_PEARL, 1);
    g.ada.vitals.pearl_cooldown = 1.;
    let used = g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().unwrap();
    assert_eq!(used.used, Used::Interaction { response: true });
    assert!(used.off_hand);
    let before = g.entities.displays[0].interaction().unwrap().interaction;
    g.ada.inventory.offhand = Some(Stack::new(Item::ENDER_PEARL, 1));
    g.world.maps.game_ticks += 1;
    assert!(g.ada.use_held(0, &mut g.world, &mut g.entities, &USE).unwrap().is_none());
    assert_eq!(g.entities.displays[0].interaction().unwrap().interaction, before);
}

#[test]
fn cli_place_consumes_the_click_before_equipping_and_only_swings_for_a_response() {
    let mut g = Game::new();
    g.ok("summon interaction 10.5 150 8.5 {height:2f}");
    for response in [false, true] {
        if response {
            g.ok("data merge entity @e[type=interaction,limit=1] {response:true}");
        }
        let mut a = Agent::new(FEET);
        a.player.yaw = 0.;
        a.player.pitch = 0.;
        a.session.profile_uuid = player_uuid("Guest");
        a.inventory.add(Item::TURTLE_HELMET, 1);
        a.execute(Command::Place, &mut g.world, &mut g.entities, &[]).unwrap();
        assert_eq!(a.swings, u32::from(response));
        assert_eq!(a.inventory.get(0).unwrap().item, Item::TURTLE_HELMET);
        let action = g.entities.displays[0].interaction().unwrap().interaction.unwrap();
        assert_eq!(action.player, player_uuid("Guest"));
    }
}
