//! v1.12 Track 1: commands see every player on the server, whatever level
//! it is in, as Java's `PlayerList` holds them (`EntitySelector.findPlayers`
//! and `findEntities`, `isWorldLimited`, `TeleportCommand`,
//! `MsgCommand`); see
//! `docs/verification/2026-12-14-v1.12-track-1-players-across-levels.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, SERVER_CALLER, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

use Dimension::{End, Nether, Overworld};

fn sky(dimension: Dimension) -> World {
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    World::new_headless(Arc::new(Generator::for_dimension(1, dimension)), saved, 2)
}

const ADA: DVec3 = DVec3::new(8.5, 150.0, 8.5);
const BO: DVec3 = DVec3::new(-20.5, 90.0, 4.5);
const CY: DVec3 = DVec3::new(0.5, 70.0, 0.5);
const DI: DVec3 = DVec3::new(30.5, 150.0, 8.5);

/// The host "Ada" and the guest "Di" in the Overworld, the guest "Bo" in
/// the Nether (with a zombie beside it), and the guest "Cy" between levels
/// on its way to the End, which isn't loaded. The commands run with the
/// Overworld swapped in.
struct Game {
    overworld: World,
    nether: World,
    here: Entities,
    there: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    levels: Vec<(Dimension, bool)>,
}

impl Game {
    fn new() -> Self {
        let mut there = Entities::new(1);
        there.spawn(MobKind::Zombie, BO + DVec3::X * 2.0);
        Self {
            overworld: sky(Overworld),
            nether: sky(Nether),
            here: Entities::new(1),
            there,
            rules: GameRules::default(),
            players: vec![
                ("Ada", PlayerSession::new(PlayerId::HOST, ADA)),
                ("Bo", PlayerSession::new(PlayerId(1), BO)),
                ("Cy", PlayerSession::new(PlayerId(2), CY)),
                ("Di", PlayerSession::new(PlayerId(3), DI)),
            ],
            levels: vec![(Overworld, true), (Nether, true), (End, false), (Overworld, true)],
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Server) -> R) -> (R, Vec<Output>) {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels = vec![
            LevelRef { dimension: Overworld, world: &mut self.overworld, entities: &mut self.here },
            LevelRef { dimension: Nether, world: &mut self.nether, entities: &mut self.there },
        ];
        let mut server = Server::new(players.collect(), Overworld, levels, &self.rules, 7);
        server.player_levels = self.levels.clone();
        let r = f(&mut server);
        (r, std::mem::take(&mut server.outputs))
    }

    #[track_caller]
    fn run_as(&mut self, player: usize, line: &str) -> (Reply, Vec<Output>) {
        let (reply, outputs) = self.with(|s| s.run(player, PermissionLevel::Owners, line));
        assert!(reply.errors.is_empty(), "player command failed with {} errors", reply.errors.len());
        (reply, outputs)
    }

    #[track_caller]
    fn console(&mut self, line: &str) -> (Reply, Vec<Output>) {
        let (reply, outputs) = self.with(|s| s.run_as_server(PermissionLevel::Owners, IVec3::ZERO, line));
        assert!(reply.errors.is_empty(), "console command failed with {} errors", reply.errors.len());
        (reply, outputs)
    }

    /// The names a selector finds, through `/tag`'s feedback-free count.
    #[track_caller]
    fn found(&mut self, player: usize, selector: &str) -> Vec<String> {
        let line = format!("tag {selector} add seen");
        if player == SERVER_CALLER {
            self.console(&line);
        } else {
            self.run_as(player, &line);
        }
        let mut seen = Vec::new();
        for (name, session) in &mut self.players {
            if session.tags.remove("seen") {
                seen.push(name.to_string());
            }
        }
        seen
    }

    fn travels(outputs: &[Output]) -> Vec<(PlayerId, Dimension, DVec3)> {
        outputs
            .iter()
            .filter_map(|o| match *o {
                Output::Travel(id, to, pos) => Some((id, to, pos)),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn explicit_summon_uuids_are_checked_in_the_destination_level() {
    let mut g = Game::new();
    for d in ["overworld", "the_nether"] {
        let cmd = format!("execute in minecraft:{d} run summon marker 8 90 8 {{UUID:[I;1,2,3,4]}}");
        g.console(&cmd);
        let (reply, _) = g.with(|s| s.run_as_server(PermissionLevel::Owners, IVec3::ZERO, &cmd));
        assert!(reply.errors.iter().any(|s| s.contains("duplicate UUIDs")));
    }
    // Java's bare UUID selector searches levels in server order.
    g.console("tag 00000001-0000-0002-0000-000300000004 add first");
    assert!(g.here.displays[0].tags.has("first"));
    assert!(!g.there.displays[0].tags.has("first"));
    g.console("kill 00000001-0000-0002-0000-000300000004");
    g.console("tag 00000001-0000-0002-0000-000300000004 add second");
    assert!(g.here.displays.is_empty());
    assert!(g.there.displays[0].tags.has("second"));
}

#[test]
fn player_selectors_read_the_whole_player_list() {
    let mut g = Game::new();
    // `findPlayers` without `isWorldLimited`: every online player, the one
    // between levels too, for the console and for a guest in the Nether.
    assert_eq!(g.found(SERVER_CALLER, "@a"), ["Ada", "Bo", "Cy", "Di"]);
    assert_eq!(g.found(1, "@a"), ["Ada", "Bo", "Cy", "Di"]);
    assert_eq!(g.found(1, "@a[gamemode=survival,limit=2]"), ["Ada", "Bo"]);
    // `distance` limits to the source's level's own players.
    assert_eq!(g.found(1, "@a[distance=..100000]"), ["Bo"]);
    assert_eq!(g.found(0, "@a[distance=..100000]"), ["Ada", "Di"]);
    assert_eq!(g.found(SERVER_CALLER, "@a[x=0,y=0,z=0,dx=100,dy=200,dz=100]"), ["Ada", "Di"]);
    // A player between levels is in no level's player list.
    assert_eq!(g.found(SERVER_CALLER, "@a[x=0,y=0,z=0,distance=..100000]"), ["Ada", "Di"]);
    // By name and by UUID, whatever its level.
    assert_eq!(g.found(0, "Bo"), ["Bo"]);
    assert_eq!(g.found(0, "Cy"), ["Cy"]);
    let uuid = voxelcraft::commands::offline_uuid("Bo");
    assert_eq!(g.found(0, &uuid), ["Bo"]);
    // ... but a UUID finds only an entity of a level (`ServerLevel.getEntity`).
    let uuid = voxelcraft::commands::offline_uuid("Cy");
    let (reply, _) = g.with(|s| s.run(0, PermissionLevel::Owners, &format!("tag {uuid} add seen")));
    assert_eq!(reply.errors, ["No entity was found"]);
}

#[test]
fn native_drops_and_pearls_lose_their_origin_during_travel_and_regain_it_on_arrival() {
    use voxelcraft::inventory::Stack;
    use voxelcraft::item::Item;
    let mut g = Game::new();
    g.here.throw_by(PlayerId::HOST, Stack::new(Item::STICK, 1), ADA, DVec3::X);
    g.here.throw_pearl(PlayerId::HOST, ADA, DVec3::Z, DVec3::ZERO);
    for (level, inside) in [(Overworld, true), (End, false), (Nether, true)] {
        g.levels[0] = (level, inside);
        for kind in ["item", "ender_pearl"] {
            g.run_as(3, &format!("execute as @e[type={kind}] on origin run tag @s add seen"));
            assert_eq!(g.players[0].1.tags.remove("seen"), inside, "{kind} at {level:?}");
        }
    }
}

#[test]
fn a_mount_follows_its_owners_profile_into_another_level_but_not_the_credits() {
    use voxelcraft::entity::holder::Uuid;
    let mut g = Game::new();
    let profile = Uuid(0x11111111_22222222_33333333_44444444);
    g.players[1].1.profile_uuid = profile;
    g.run_as(0, "summon donkey ~ ~ ~ {Tame:1b,Owner:'Bo'}");
    let command = "execute as @e[type=donkey] on owner run tag @s add seen";
    g.run_as(0, command);
    assert!(g.players[1].1.tags.remove("seen"));
    g.levels[1] = (Nether, false);
    g.run_as(0, command);
    assert!(!g.players[1].1.tags.has("seen"));
    // A reused player number cannot take the offline owner's place.
    g.levels[1] = (Nether, true);
    g.players[1].1.profile_uuid = Uuid(7);
    g.run_as(0, command);
    assert!(!g.players[1].1.tags.has("seen"));
    g.players[2].1.profile_uuid = profile;
    g.levels[2] = (Nether, true);
    g.here.refresh_player_references([(Uuid(7), PlayerId(1)), (profile, PlayerId(2))]);
    g.run_as(0, command);
    assert!(g.players[2].1.tags.has("seen"));
    assert_eq!(g.here.mobs[0].mount.as_ref().unwrap().owner, Some(PlayerId(2)));
}

#[test]
fn entity_selectors_read_each_level_in_order() {
    let mut g = Game::new();
    // `type=player` makes `@e` read the player list, as `@a` does
    // (`EntitySelectorOptions` "type": `setIncludesEntities(false)`).
    assert_eq!(g.found(SERVER_CALLER, "@e[type=player]"), ["Ada", "Bo", "Cy", "Di"]);
    // Otherwise `findEntities`: each level's entities (players among
    // them) in `getAllLevels` order; a player between levels is in none.
    assert_eq!(g.found(SERVER_CALLER, "@e[type=!zombie]"), ["Ada", "Bo", "Di"]);
    let (reply, _) = g.console("execute if entity @e[type=zombie]");
    assert_eq!(reply.feedback, ["Test passed. Count: 1"]);
    // Limited to the source's level by `distance`.
    let (reply, _) = g.with(|s| {
        s.run_as_server(PermissionLevel::Owners, IVec3::ZERO, "execute if entity @e[type=zombie,distance=0..]")
    });
    assert_eq!(reply.errors, ["Test failed"]);
    let (reply, _) = g.with(|s| s.run(1, PermissionLevel::Owners, "execute if entity @e[type=zombie,distance=..10]"));
    assert_eq!(reply.feedback, ["Test passed. Count: 1"]);
    assert_eq!(g.found(1, "@e[type=player,distance=..100000]"), ["Bo"]);
    // `@n` from the guest's place: its own level's nearest, itself.
    assert_eq!(g.found(1, "@n[type=player]"), ["Bo"]);
}

#[test]
fn arbitrary_entity_limits_keep_level_order_when_a_function_opens_levels_late() {
    let mut g = Game::new();
    let (reply, _) = g.with(|s| {
        // The Nether was open first. Keep existing command targets' level
        // indices intact while finding entities in registry order.
        s.levels.reverse();
        let result = s.run(0, PermissionLevel::Owners, "tag @e[type=!zombie,limit=1] add first");
        assert_eq!(s.levels[0].dimension, Nether);
        result
    });
    assert!(reply.errors.is_empty(), "{reply:?}");
    assert!(g.players[0].1.tags.has("first"));
    assert!(!g.players[1].1.tags.has("first"));
}

#[test]
fn nearest_compares_raw_distance_across_levels() {
    let mut g = Game::new();
    // `ORDER_NEAREST` sorts by `distanceToSqr` from the source's position,
    // and `@p` isn't limited to the source's level (Java 26.4's
    // `EntitySelectorParser` sets `isWorldLimited` only for the position
    // and distance options).
    assert_eq!(g.found(SERVER_CALLER, "@p"), ["Cy"]);
    assert_eq!(g.found(0, "@p"), ["Ada"]);
    assert_eq!(g.found(0, "@a[sort=furthest,limit=2]"), ["Bo", "Cy"]);
    // With a distance, only the source's level's.
    assert_eq!(g.found(SERVER_CALLER, "@p[distance=0..]"), ["Ada"]);
}

#[test]
fn damage_names_the_attacker_even_if_the_victims_level_reuses_its_local_id() {
    use voxelcraft::entity::trident::Owner;
    use voxelcraft::inventory::StackName;

    let mut g = Game::new();
    g.here.spawn(MobKind::Cow, ADA + DVec3::X);
    g.here.mobs[0].name = StackName::new("Visitor").unwrap();
    g.there.mobs[0].name = StackName::new("Resident").unwrap();
    g.here.ensure_mob_ids();
    g.there.ensure_mob_ids();
    let resident = g.there.mobs[0].uid;
    assert_eq!(g.here.mobs[0].uid, resident);
    g.console("damage Bo 100 mob_attack by @e[type=cow,limit=1]");
    let vitals = &mut g.players[1].1.vitals;
    let Owner::Mob(killer) = vitals.killer.as_ref().unwrap().owner else { panic!("expected a mob") };
    assert_ne!(killer, resident);
    vitals.name_killer(|_| g.there.attacker(killer));
    assert_eq!(vitals.death.as_deref(), Some("was slain by Visitor"));
    assert_eq!(g.there.attacker(resident).unwrap().name, "Resident");
    assert_eq!(g.there.mobs.len(), 1);
    g.there.spawn(MobKind::Pig, BO);
    g.there.ensure_mob_ids();
    assert_ne!(g.there.mobs[1].uid, killer, "attribution must survive another mob spawning");
}

#[test]
fn execute_summon_can_blame_the_new_mob_before_either_mob_ticks() {
    use voxelcraft::entity::trident::Owner;

    let mut g = Game::new();
    g.here.spawn(MobKind::Sheep, ADA);
    g.run_as(0, "execute summon zombie run damage Di 100 mob_attack by @s");
    let vitals = &mut g.players[3].1.vitals;
    let Owner::Mob(killer) = vitals.killer.as_ref().unwrap().owner else { panic!("expected a mob") };
    assert_ne!(killer, 0);
    assert_ne!(killer, g.here.mobs[0].uid);
    assert_eq!(killer, g.here.mobs[1].uid);
    vitals.name_killer(|_| g.here.attacker(killer));
    assert_eq!(vitals.death.as_deref(), Some("was slain by Zombie"));
}

#[test]
fn teleports_and_messages_reach_other_levels() {
    let mut g = Game::new();
    // To a player in another level: into its level, at its place.
    let (_, outputs) = g.run_as(0, "tp Ada Bo");
    assert_eq!(Game::travels(&outputs), [(PlayerId::HOST, Nether, BO)]);
    let (_, outputs) = g.run_as(1, "tp @s Di");
    assert_eq!(Game::travels(&outputs), [(PlayerId(1), Overworld, DI)]);
    let (_, outputs) = g.console("tp Di Bo");
    assert_eq!(Game::travels(&outputs), [(PlayerId(3), Nether, BO)]);
    // The guest between levels goes where it was sent, even within the
    // level it is bound for.
    let (_, outputs) = g.console("execute in the_end run tp Cy 1 70 1");
    assert_eq!(Game::travels(&outputs), [(PlayerId(2), End, DVec3::new(1.5, 70.0, 1.5))]);
    // Within its own level a player moves at once.
    let (_, outputs) = g.console("execute in the_nether run tp Bo -10 90 4");
    assert!(Game::travels(&outputs).is_empty());
    assert_eq!(g.players[1].1.player.pos, DVec3::new(-9.5, 90.0, 4.5));
    // `/msg` to anyone on the list.
    let (reply, outputs) = g.run_as(3, "msg Bo hello");
    assert!(reply.errors.is_empty());
    assert!(
        outputs.iter().any(|o| matches!(o, Output::Chat(PlayerId(1), line) if line.contains("hello"))
            || matches!(o, Output::ChatText(PlayerId(1), line) if line.to_string().contains("hello"))),
        "{outputs:?}"
    );
}

#[test]
fn player_commands_act_in_the_players_own_level() {
    let mut g = Game::new();
    // Each player's source is its own level.
    let (reply, _) = g.run_as(1, "data get entity @s Dimension");
    assert_eq!(reply.feedback, ["Bo has the following entity data: \"minecraft:the_nether\""]);
    let (reply, _) = g.console("data get entity Cy Dimension");
    assert_eq!(reply.feedback, ["Cy has the following entity data: \"minecraft:the_end\""]);
    // `/execute at` a player runs in its level.
    let (reply, _) = g.console("execute at Bo if entity @e[type=zombie,distance=..5]");
    assert_eq!(reply.feedback, ["Test passed. Count: 1"]);
    // Items and modes reach a player in another level.
    g.console("give Bo minecraft:stone 3");
    let (reply, _) = g.console("clear Bo stone 0");
    assert_eq!(reply.feedback, ["Found 3 matching item(s) on player Bo"]);
    let (_, outputs) = g.console("gamemode creative Bo");
    assert_eq!(g.players[1].1.mode, GameMode::Creative);
    assert!(outputs.contains(&Output::Mode(PlayerId(1), GameMode::Creative)));
    // A spectator spectating a player in another level goes there
    // (`ServerPlayer.setCamera`).
    g.console("gamemode spectator Di");
    let (_, outputs) = g.console("spectate Bo Di");
    assert_eq!(Game::travels(&outputs), [(PlayerId(3), Nether, DVec3::new(-20.5, 90.0, 4.5))]);
    // `/list` names everyone, the host first.
    let (reply, _) = g.console("list");
    assert_eq!(reply.feedback, ["There are 4 of a max of 8 players online: Ada, Bo, Cy, Di"]);
}
