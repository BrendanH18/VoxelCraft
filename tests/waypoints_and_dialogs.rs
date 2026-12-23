//! v1.8 Track 7 (DEF-03): `/waypoint` and `/dialog` run in a headless
//! game with Java's messages, what hides a player from the list, and the
//! locator bar icon a command sets saved and read back with the player and
//! the mob. See
//! `docs/verification/2026-12-07-v1.8-track-7-locator-bar-dialogs.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::dialog::Registry;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::waypoints::{self, Icon};
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo" in an empty sky.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    registry: Registry,
    outputs: Vec<Output>,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        for _ in 0..10_000 {
            world.update(FEET);
            if world.is_loaded(IVec3::new(8, 150, 8)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(world.is_loaded(IVec3::new(8, 150, 8)));
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![
                ("Ada", PlayerSession::new(PlayerId::HOST, FEET)),
                ("Bo", PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0)),
            ],
            registry: Registry::builtin(),
            outputs: Vec::new(),
        }
    }

    fn run(&mut self, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players.collect(), Dimension::Overworld, levels, &self.rules, 7);
        server.dialogs = Some(&self.registry);
        let reply = server.run(0, PermissionLevel::Owners, line);
        self.outputs.extend(std::mem::take(&mut server.outputs));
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
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked: {reply:?}")).clone()
    }

    fn bo(&mut self) -> &mut PlayerSession {
        &mut self.players[1].1
    }
}

/// `/waypoint list` names the level's transmitters: every player, unless
/// sneaking or wearing a carved pumpkin, and a mob only once `/attribute`
/// gives it a transmit range.
#[test]
fn waypoint_list_names_the_transmitting_players_and_mobs() {
    let mut g = Game::new();
    assert_eq!(g.ok("waypoint list"), "2 waypoint(s) in minecraft:overworld: Ada, Bo");
    g.bo().player.crouching = true;
    assert_eq!(g.ok("waypoint list"), "1 waypoint(s) in minecraft:overworld: Ada");
    g.bo().player.crouching = false;
    let helmet = voxelcraft::item::ArmorPiece::Helmet as usize;
    g.bo().inventory.armor[helmet] = Some(voxelcraft::inventory::Stack::new(Block::CARVED_PUMPKIN, 1));
    assert_eq!(g.ok("waypoint list"), "1 waypoint(s) in minecraft:overworld: Ada");
    // The pumpkin hides by its `attribute_modifiers`, which a stack may have
    // others in place of.
    g.bo().inventory.armor[helmet] =
        voxelcraft::agent::item_argument::parse("carved_pumpkin[attribute_modifiers=[]]").ok();
    assert_eq!(g.ok("waypoint list"), "2 waypoint(s) in minecraft:overworld: Ada, Bo");
    g.bo().inventory.armor[helmet] = None;

    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b}");
    assert_eq!(g.ok("waypoint list"), "2 waypoint(s) in minecraft:overworld: Ada, Bo");
    g.ok("attribute @e[type=zombie,limit=1] minecraft:waypoint_transmit_range base set 100");
    assert_eq!(g.ok("waypoint list"), "3 waypoint(s) in minecraft:overworld: Ada, Bo, Zombie");

    // Everyone hidden: Java's empty message.
    g.ok("attribute Ada minecraft:waypoint_transmit_range base set 0");
    g.ok("attribute Bo minecraft:waypoint_transmit_range base set 0");
    g.ok("kill @e[type=zombie]");
    g.entities.mobs.retain(|m| m.kind != MobKind::Zombie);
    assert_eq!(g.ok("waypoint list"), "No waypoints in minecraft:overworld");
}

/// `/waypoint modify` with Java's messages and errors, and the icon saved
/// and loaded with the player's profile and with the mob.
#[test]
fn waypoint_modify_sets_icons_that_save_and_reload() {
    let mut g = Game::new();
    assert_eq!(g.ok("waypoint modify Bo color red"), "Waypoint color is now red");
    assert_eq!(g.bo().waypoint_icon.color, Some(0xFF5555));
    assert_eq!(g.ok("waypoint modify Bo color hex 0F8"), "Waypoint color is now 00FF88");
    assert_eq!(g.ok("waypoint modify Bo style set bowtie"), "Waypoint style changed");
    assert_eq!(g.bo().waypoint_icon, Icon { style: "minecraft:bowtie".into(), color: Some(0x00FF88) });

    // Saved as Java's `locator_bar_icon` and read back.
    let saved = g.bo().waypoint_icon.to_json();
    assert_eq!(saved, serde_json::json!({"style": "minecraft:bowtie", "color": 0x00FF88}));
    assert_eq!(Icon::from_json(&saved), Some(g.bo().waypoint_icon.clone()));

    assert_eq!(g.ok("waypoint modify Bo color reset"), "Reset waypoint color");
    assert_eq!(g.ok("waypoint modify Bo style reset"), "Waypoint style changed");
    assert!(!g.bo().waypoint_icon.has_data(), "a reset icon is not saved");

    assert!(g.err("waypoint modify Bo color hex 12345").contains("Invalid hex color code '12345'"));
    assert!(g.err("waypoint modify Bo color purplish").contains("Unknown color 'purplish'"));
    // An item entity is not living, so not a waypoint.
    g.entities.drop_from_block(voxelcraft::inventory::Stack::new(Block::STONE, 1), IVec3::new(8, 150, 12));
    assert_eq!(g.err("waypoint modify @e[type=item,limit=1] color red"), "Selected entity is not a waypoint");

    // A mob's icon saves with its identity, and only while it has data.
    g.ok("summon zombie 8.5 150 12.5 {NoAI:1b}");
    g.ok("waypoint modify @e[type=zombie,limit=1] color hex 123456");
    let zombie = |e: &Entities| e.mobs.iter().find(|m| m.kind == MobKind::Zombie).unwrap().waypoint_icon.clone();
    assert_eq!(zombie(&g.entities).as_deref().and_then(|i| i.color), Some(0x123456));
    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let mut reloaded = Entities::new(1);
    reloaded.load_props(&props);
    assert_eq!(zombie(&reloaded), zombie(&g.entities));
    g.ok("waypoint modify @e[type=zombie,limit=1] color reset");
    assert_eq!(zombie(&g.entities), None);
}

/// A team's colour colours a waypoint with no colour of its own.
#[test]
fn team_colours_fill_in_an_unset_colour() {
    let icon = Icon::default();
    assert_eq!(icon.assigned(Some(voxelcraft::scoreboard::TeamColor::Blue)).color, Some(0x5555FF));
    let own = Icon { color: Some(0x112233), ..Icon::default() };
    assert_eq!(own.assigned(Some(voxelcraft::scoreboard::TeamColor::Blue)).color, Some(0x112233));
    assert_eq!(waypoints::DEFAULT_STYLE, "minecraft:default");
}

/// `/dialog show` and `/dialog clear` with Java's messages: a registry id
/// or an inline dialog, to one player or several.
#[test]
fn dialog_show_and_clear_reach_each_target() {
    let mut g = Game::new();
    assert_eq!(g.ok("dialog show Bo minecraft:server_links"), "Displayed dialog to Bo");
    assert!(
        matches!(&g.outputs[..], [Output::Dialog(PlayerId(1), Some(s))] if s.id.as_deref() == Some("minecraft:server_links"))
    );
    g.outputs.clear();

    let reply =
        g.ok(r#"dialog show @a {type:"minecraft:notice",title:"Hello",body:{type:"plain_message",contents:"Hi"}}"#);
    assert_eq!(reply, "Displayed dialog to 2 players");
    assert_eq!(g.outputs.len(), 2);
    for out in &g.outputs {
        let Output::Dialog(_, Some(shown)) = out else { panic!("{out:?}") };
        assert!(shown.id.is_none());
        assert_eq!(shown.inline.as_ref().unwrap()["title"], "Hello");
    }
    g.outputs.clear();

    assert_eq!(g.ok("dialog clear Ada"), "Cleared dialog for Ada");
    assert_eq!(g.outputs, vec![Output::Dialog(PlayerId::HOST, None)]);

    assert_eq!(
        g.err("dialog show Bo minecraft:nothing"),
        "Can't find element 'minecraft:nothing' in registry 'minecraft:dialog'"
    );
    assert!(!g.err(r#"dialog show Bo {type:"minecraft:notice"}"#).is_empty(), "a dialog needs a title");
}
