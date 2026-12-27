//! v1.15: command-created objects use the same entities, ticks, interactions
//! and persistence as objects that came from players or the world.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{self, Known, LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::decor::{Effect, Kind as DecorKind};
use voxelcraft::entity::minecart::CartKind;
use voxelcraft::entity::targets::Key;
use voxelcraft::entity::trial::TrialRules;
use voxelcraft::entity::{Ctx, Entities, EntityEvent, MobKind, PlayerId, Target};
use voxelcraft::inventory::{Inventory, Stack};
use voxelcraft::item::{ArmorMaterial, ArmorPiece, Item};
use voxelcraft::rules::GameRules;
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

#[path = "summon_objects/object_flags.rs"]
mod object_flags;

const FEET: DVec3 = DVec3::new(8.5, 150., 8.5);

struct Game {
    world: World,
    entities: Entities,
    host: PlayerSession,
    board: Scoreboard,
    seed: u64,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let cell = FEET.floor().as_ivec3();
        for _ in 0..10_000 {
            world.update(FEET);
            if world.is_loaded(cell) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(world.is_loaded(cell));
        Self {
            world,
            entities: Entities::new(1),
            host: PlayerSession::new(PlayerId::HOST, FEET),
            board: Scoreboard::default(),
            seed: 7,
        }
    }

    fn run(&mut self, line: &str) -> Reply {
        self.run_with(None, line)
    }

    fn run_with(&mut self, other: Option<&mut Game>, line: &str) -> Reply {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host }];
        let mut levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        if let Some(other) = other {
            levels.push(LevelRef {
                dimension: Dimension::Nether,
                world: &mut other.world,
                entities: &mut other.entities,
            });
        }
        self.seed += 2;
        let rules = GameRules::default();
        let mut server = Server::new(players, Dimension::Overworld, levels, &rules, self.seed);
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
    fn err(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert!(reply.feedback.is_empty(), "unexpected command feedback");
        reply.errors.into_iter().next().expect("expected a command error")
    }

    #[track_caller]
    fn check(&mut self, id: &str, field: &str, expected: &str) {
        let line = format!("data get entity @e[type={id},limit=1] {field}");
        let text = self.ok(&line);
        assert!(text.ends_with(&format!(": {expected}")), "unexpected {field} for {id}");
    }

    fn reload(&mut self) {
        let mut props = BTreeMap::new();
        self.entities.save_props(&mut props);
        self.entities = Entities::new(42);
        self.entities.load_props(&props);
        let falling = self.world.falling_to_string();
        let motion = self.world.falling_motion_to_string();
        self.world.load_falling_with_motion(&falling, &motion);
    }

    fn tick(&mut self) -> Vec<EntityEvent> {
        let ctx = Ctx {
            players: vec![Target::new(PlayerId::HOST, FEET, false)],
            daylight: 1.,
            spawn_light: voxelcraft::simulation::lighting::SpawnLight::DAY,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        };
        self.entities.update(0.05, &self.world, &ctx)
    }
}

#[track_caller]
fn across(here: &mut Game, there: &mut Game, line: &str) -> String {
    let reply = here.run_with(Some(there), line);
    assert!(reply.errors.is_empty(), "command failed with {} errors", reply.errors.len());
    reply.feedback.join("\n")
}

fn registry() -> impl Iterator<Item = &'static str> {
    include_str!("../src/world/debug_world/entity_types.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
}

// EntityTypes.noSummon excludes players and fishing hooks.
fn summonable() -> impl Iterator<Item = &'static str> {
    registry().filter(|id| !matches!(*id, "player" | "fishing_bobber"))
}

#[test]
fn java_registry_covers_both_command_forms_and_real_targets() {
    let offers =
        |line| commands::suggestions_with(line, &[], &Known::default(), PermissionLevel::Owners, false).unwrap().1;
    let summon = offers("/summon ");
    let execute = offers("/execute summon ");
    for id in summonable() {
        assert!(summon.iter().any(|s| s == id), "/summon missing {id}");
        assert!(execute.iter().any(|s| s == id), "/execute summon missing {id}");
    }
    for suggestions in [&summon, &execute] {
        assert!(suggestions.iter().all(|s| !matches!(s.as_str(), "player" | "fishing_bobber")));
    }
    assert_eq!(
        commands::complete("/summon minecraft:poplar_ch", &[]).as_deref(),
        Some("/summon minecraft:poplar_chest_boat")
    );
    assert_eq!(commands::complete("/execute summon dragon_f", &[]).as_deref(), Some("/execute summon dragon_fireball"));
    let mut g = Game::new();
    for id in summonable() {
        let payload = match id {
            "item" => ",Item:{id:'minecraft:diamond'}",
            "ominous_item_spawner" => ",item:{id:'minecraft:bread'}",
            _ => "",
        };
        let line = format!("summon minecraft:{id} 8.5 151 8.5 {{Tags:[one_{id}]{payload}}}");
        assert!(commands::handles(&line, &[]), "not routed to server commands: {id}");
        assert!(g.ok(&line).starts_with("Summoned new "), "{id}");
        let query = format!("execute if entity @e[type=minecraft:{id},tag=one_{id}]");
        assert!(g.ok(&query).starts_with("Test passed"), "{id}");
    }
    assert_eq!(g.entities.wild_dragons.dragons.len(), 1);
    assert!(g.entities.fight.is_none());
    assert_eq!(g.entities.minecarts.len(), 30);
    assert_eq!(g.entities.orbs[0].value, 0);
    assert_eq!(g.entities.pearls[0].owner, None);
    assert!(g.entities.pearls[0].ticket().is_none());
    assert_eq!(g.entities.clouds[0].duration, -1);
    assert_eq!(g.entities.clouds[0].wait_time, 20);
    assert_eq!(g.entities.tnt[0].fuse, 4.);
    g.reload();
    for id in summonable() {
        let query = format!("execute if entity @e[type={id},tag=one_{id}]");
        if matches!(id, "lightning_bolt" | "leash_knot") {
            g.err(&query);
        } else {
            assert!(g.ok(&query).starts_with("Test passed"), "{id} lost on reload");
        }
    }
}

#[test]
fn command_spawns_load_their_own_chunk_and_use_half_open_bounds() {
    let mut g = Game::new();
    let far = glam::IVec3::new(2000, 150, 2000);
    assert!(!g.world.is_loaded(far));
    g.ok("summon fireball 2000 150 2000");
    assert!(g.world.is_loaded(far));
    assert_eq!(g.entities.fireballs.len(), 1);
    assert!(g.world.forced.is_empty());
    g.ok("summon marker 8 -20000000 8");
    g.err("summon marker 8 20000000 8");
    g.err("summon marker 30000000 0 0");
    g.err("summon marker -30000001 0 0");
    assert_eq!(g.entities.displays.len(), 1);
}

#[test]
fn failed_summons_append_nothing_and_invalid_types_have_a_diagnostic() {
    let mut g = Game::new();
    for id in ["player", "fishing_bobber"] {
        let line = format!("summon minecraft:{id}");
        assert!(commands::handles(&line, &[]));
        assert!(g.err(&line).contains("Can't summon entity of type"));
    }
    for line in ["summon no_such_thing", "execute summon other:ice_ball run say x"] {
        assert!(g.err(line).contains("Can't find element"));
    }
    for line in [
        "summon item",
        "summon item ~ ~ ~ {Item:{id:'minecraft:diamond',count:0}}",
        "summon item ~ ~ ~ {Item:{id:'minecraft:no_such_item'}}",
        "execute summon item run say x",
        "summon falling_block ~ ~ ~ {BlockState:'minecraft:no_such_block'}",
        "summon falling_block ~ ~ ~ {BlockState:'minecraft:stone',TileEntityData:{Items:[]}}",
        "summon falling_block ~ ~ ~ {BlockState:'minecraft:spawner',TileEntityData:{SpawnData:{entity:{id:'bad'}}}}",
        "summon spawner_minecart ~ ~ ~ {SpawnData:{entity:{id:'minecraft:no_such_mob'}}}",
        "summon end_crystal 40000000 0 0",
        "summon fireball 0 -20000001 0",
    ] {
        g.err(line);
    }
    assert!(g.entities.items.is_empty() && g.entities.item_spawners.is_empty());
    assert!(g.entities.crystals.list.is_empty() && g.entities.fireballs.is_empty());
    assert!(g.entities.minecarts.is_empty() && g.world.falling_blocks().is_empty());
}

#[test]
fn empty_ominous_spawners_take_a_stack_from_execute_or_expire_without_dropping() {
    let mut g = Game::new();
    let rules = TrialRules { spawner_blocks: true, spawn_mobs: false, peaceful: false };
    let id = "ominous_item_spawner";
    g.ok("summon ominous_item_spawner");
    g.check(id, "spawn_item_after_ticks", "0L");
    g.reload();
    assert_eq!(g.entities.item_spawners.len(), 1);
    assert!(g.entities.item_spawners[0].item.is_none());
    g.entities.tick_trial(&mut g.world, &[], rules);
    assert!(g.entities.item_spawners.is_empty() && g.entities.items.is_empty());

    g.ok("execute summon ominous_item_spawner run data merge entity @s {item:{id:'minecraft:diamond',count:2},spawn_item_after_ticks:40L}");
    g.check(id, "item.id", "\"minecraft:diamond\"");
    g.entities.tick_trial(&mut g.world, &[], rules);
    g.ok("data modify entity @e[type=ominous_item_spawner,limit=1] spawn_item_after_ticks set value 2L");
    g.reload();
    g.entities.tick_trial(&mut g.world, &[], rules);
    assert!(g.entities.item_spawners.is_empty());
    assert_eq!(g.entities.items.len(), 1);
    assert_eq!(g.entities.items[0].stack, Stack::new(Item::DIAMOND, 2));

    g.ok("summon ominous_item_spawner ~ ~ ~ {item:{id:'minecraft:bread'}}");
    g.ok("data remove entity @e[type=ominous_item_spawner,limit=1] item");
    g.err("data get entity @e[type=ominous_item_spawner,limit=1] item");
    g.entities.tick_trial(&mut g.world, &[], rules);
    assert!(g.entities.item_spawners.is_empty());
    assert_eq!(g.entities.items.len(), 1);
}

#[test]
fn execute_summon_changes_source_and_batched_removal_preserves_the_other_targets() {
    let mut g = Game::new();
    for id in
        ["ice_ball", "egg", "snowball", "wind_charge", "ender_pearl", "lightning_bolt", "minecart", "falling_block"]
    {
        g.ok(&format!("execute summon {id} run tag @s add remove_me"));
        g.ok(&format!("execute as @e[type={id},tag=remove_me] run tp @s 9.5 153 8.5"));
        g.check(id, "Pos[1]", "153.0d");
    }
    g.ok("summon ice_ball ~ ~ ~ {Tags:[keep]}");
    g.ok("summon falling_block ~ ~ ~ {BlockState:'minecraft:stone',Tags:[keep]}");
    g.ok("summon falling_block ~ ~ ~ {Tags:[remove_me]}");
    g.ok("kill @e[tag=remove_me]");
    assert_eq!(g.entities.thrown.len(), 1);
    assert!(g.entities.thrown[0].identity.tags.has("keep"));
    assert!(g.entities.pearls.is_empty() && g.entities.lightning.is_empty() && g.entities.minecarts.is_empty());
    assert_eq!(g.world.falling_blocks().len(), 1);
    g.check("falling_block", "BlockState", "\"minecraft:stone\"");
}

#[test]
fn scores_follow_objects_after_removal_and_reload() {
    let mut g = Game::new();
    g.ok("scoreboard objectives add flight dummy");
    g.ok("summon snowball ~ ~ ~ {Tags:[remove_me]}");
    let ids = [
        "snowball",
        "egg",
        "ender_pearl",
        "dragon_fireball",
        "fireball",
        "area_effect_cloud",
        "evoker_fangs",
        "falling_block",
        "shulker_bullet",
        "ender_dragon",
    ];
    for (n, id) in ids.iter().enumerate() {
        g.ok(&format!("execute summon {id} run scoreboard players set @s flight {n}"));
    }
    g.ok("kill @e[tag=remove_me]");
    g.reload();
    for (n, id) in ids.iter().enumerate() {
        let query = format!("execute if score @e[type={id},limit=1] flight matches {n}");
        assert_eq!(g.ok(&query), "Test passed", "{id}");
    }
}

#[test]
fn projectile_motion_payloads_and_tags_round_trip_through_live_data_and_saves() {
    let mut g = Game::new();
    let ids = [
        ("arrow", "pickup:1b,damage:4.5d,crit:1b,PierceLevel:2b"),
        ("spectral_arrow", "Duration:31"),
        ("trident", "pickup:2b,DealtDamage:1b"),
        ("egg", "Item:{id:'minecraft:blue_egg'}"),
        ("ender_pearl", "Item:{id:'minecraft:ender_pearl'}"),
        ("eye_of_ender", "Item:{id:'minecraft:ender_eye'}"),
        (
            "splash_potion",
            "Item:{id:'minecraft:splash_potion',components:{'minecraft:potion_contents':{potion:'minecraft:poison'}}}",
        ),
        (
            "lingering_potion",
            "Item:{id:'minecraft:lingering_potion',components:{'minecraft:potion_contents':{potion:'minecraft:swiftness'}}}",
        ),
        ("firework_rocket", "Life:2,LifeTime:63,ShotAtAngle:1b"),
        ("fireball", "ExplosionPower:3b,acceleration_power:0.25d"),
        ("small_fireball", "acceleration_power:0.125d"),
        ("dragon_fireball", "acceleration_power:0.25d"),
        ("wither_skull", "dangerous:1b"),
        ("shulker_bullet", "Steps:17,Dir:2b,TXD:0.5d"),
    ];
    for (id, extra) in ids {
        g.ok(&format!("summon {id} 8.5 151 8.5 {{Pos:[1d,2d,3d],Motion:[0.25d,0.125d,11d],Tags:[moving],{extra}}}"));
    }
    for pass in 0..2 {
        if pass == 1 {
            g.reload();
        }
        for (id, _) in ids {
            g.check(id, "Pos[1]", "151.0d");
            g.check(id, "Motion[0]", "0.25d");
            g.check(id, "Motion[2]", "0.0d");
            g.check(id, "Tags[0]", "\"moving\"");
        }
        g.check("arrow", "damage", "4.5d");
        g.check("arrow", "PierceLevel", "2b");
        g.check("spectral_arrow", "Duration", "31");
        g.check("trident", "DealtDamage", "1b");
        g.check("firework_rocket", "LifeTime", "63");
        g.check("fireball", "ExplosionPower", "3b");
        g.check("dragon_fireball", "acceleration_power", "0.25d");
        g.check("wither_skull", "dangerous", "1b");
        g.check("shulker_bullet", "Steps", "17");
        g.check("egg", "Item.id", "\"minecraft:blue_egg\"");
        assert_eq!(g.entities.potions[0].potion.info().id, "poison");
        assert_eq!(g.entities.potions[1].potion.info().id, "swiftness");
    }
    g.ok("data merge entity @e[type=fireball,limit=1] {Motion:[0d,0.5d,0d],ExplosionPower:2b}");
    g.check("fireball", "Motion[1]", "0.5d");
    assert_eq!(g.entities.fireballs[0].power, 2);
    assert_eq!(g.entities.pearls[0].owner, None);
}

#[test]
fn supplied_uuids_share_one_namespace_and_only_summoning_can_set_them() {
    let mut g = Game::new();
    for (i, id) in ["falling_block", "armor_stand", "cow", "minecart", "snowball", "marker", "lightning_bolt"]
        .into_iter()
        .enumerate()
    {
        let i = i + 1;
        let uuid = format!("00000001-0000-0002-0000-00030000000{i}");
        g.ok(&format!("summon {id} ~ ~ ~ {{UUID:[I;1,2,3,{i}]}}"));
        g.ok(&format!("tag {uuid} add placed"));
        for other in ["pig", "glow_item_frame", "chest_minecart", "text_display", "falling_block"] {
            let err = g.err(&format!("summon {other} ~ ~ ~ {{UUID:[I;1,2,3,{i}]}}"));
            assert!(err.contains("duplicate UUIDs"), "expected a duplicate UUID error for {other} after {id}");
        }
    }
    assert_eq!(g.world.falling_blocks().len(), 1);
    assert_eq!(g.entities.displays.len(), 1);
    assert_eq!(g.entities.mobs.len(), 1);
    assert_eq!(g.entities.decor.len(), 1);
    assert_eq!(g.entities.minecarts.len(), 1);
    let cow = "00000001-0000-0002-0000-000300000003";
    g.ok(&format!("data merge entity {cow} {{UUID:[I;9,8,7,6],Silent:1b}}"));
    g.reload();
    for i in 1..=5 {
        g.ok(&format!("tag 00000001-0000-0002-0000-00030000000{i} remove placed"));
    }
    assert!(g.ok(&format!("data get entity {cow} Silent")).ends_with(": 1b"));
}

#[test]
fn a_dying_shooter_is_still_the_origin_until_removed_with_or_without_a_uuid() {
    let mut g = Game::new();
    g.entities.spawn(MobKind::Cow, FEET);
    g.entities.ensure_mob_ids();
    g.entities.arrows.push(voxelcraft::entity::Arrow::mob_shot(
        FEET + DVec3::Y * 3.,
        DVec3::X,
        voxelcraft::simulation::damage::Cause::ARROW,
        g.entities.mobs[0].uid,
    ));
    g.ok("kill @e[type=cow]");
    assert!(!g.entities.target_alive(Key::Mob(0)));
    assert!(g.ok("execute unless entity @e[type=cow]").starts_with("Test passed"));
    let current = "execute as @e[type=arrow] on origin if entity @s[type=cow]";
    // A numeric shooter and one read back from NBT must agree.
    assert!(g.ok(current).starts_with("Test passed"));
    g.ok("data get entity @e[type=arrow,limit=1] Owner");
    assert!(g.entities.mobs[0].uuid.is_some());
    assert!(g.ok(current).starts_with("Test passed"));
    g.ok("execute as @e[type=arrow] on origin run tp 9.5 152 9.5");
    assert_eq!(g.entities.mobs[0].pos, DVec3::new(9.5, 152., 9.5));
    g.entities.remove_targets(vec![Key::Mob(0)]);
    assert!(g.ok("execute as @e[type=arrow] on origin run data get entity @s UUID").is_empty());
}

#[test]
fn reading_a_native_arrow_gives_its_shooter_a_persistent_uuid() {
    let mut g = Game::new();
    g.entities.spawn(MobKind::Cow, FEET);
    g.entities.ensure_mob_ids();
    let cow = &g.entities.mobs[0];
    assert!(!cow.uuid.is_some());
    g.entities.arrows.push(voxelcraft::entity::Arrow::mob_shot(
        FEET,
        DVec3::X,
        voxelcraft::simulation::damage::Cause::ARROW,
        cow.uid,
    ));
    let owner = g.ok("data get entity @e[type=arrow,limit=1] Owner");
    let owner = owner.split_once(": ").unwrap().1;
    assert!(g.entities.mobs[0].uuid.is_some());
    g.reload();
    g.check("cow", "UUID", owner);
    g.check("arrow", "Owner", owner);
}

#[test]
fn a_remote_owner_replaces_the_local_shooter_without_protecting_its_namesake() {
    let (mut here, mut there) = (Game::new(), Game::new());
    for x in 5..=12 {
        here.world.set_block(IVec3::new(x, 149, 5), Block::STONE);
    }
    here.ok("summon pig 10.5 150 5.5");
    there.ok("summon cow ~ ~ ~ {UUID:[I;1,2,3,4]}");
    here.ok("summon arrow 7.5 150.65 5.5 {Motion:[1d,0d,0d],damage:6.5d}");
    here.ok("data modify entity @e[type=arrow,limit=1] Owner set from entity @e[type=pig,limit=1] UUID");
    there.entities.ensure_mob_ids();
    let uid = there.entities.mobs[0].uid;
    assert_ne!(uid, 0);
    assert_eq!(here.entities.arrows[0].shooter, Some(uid));
    across(
        &mut here,
        &mut there,
        "data modify entity @e[type=arrow,limit=1] Owner set from entity @e[type=cow,limit=1] UUID",
    );
    let owner = there.ok("data get entity @e[type=cow,limit=1] UUID");
    let owner = owner.split_once(": ").unwrap().1;
    for _ in 0..2 {
        assert_eq!(here.entities.arrows[0].shooter, None);
        here.check("arrow", "Owner", owner);
        assert!(
            across(&mut here, &mut there, "execute as @e[type=arrow] on origin if entity @s[type=cow]")
                .starts_with("Test passed")
        );
        assert!(here.ok("execute as @e[type=arrow] on origin run data get entity @s UUID").is_empty());
        here.reload();
        there.reload();
    }
    let events: Vec<_> = (0..4).flat_map(|_| here.tick()).collect();
    assert_eq!(here.entities.mobs[0].health, 3.);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EntityEvent::MobShot { kind: MobKind::Pig, player_kill: false, owner: None, .. }))
    );
    assert!(!events.iter().any(|event| matches!(event, EntityEvent::MobHit { .. } | EntityEvent::OwnerHurt { .. })));
}

#[test]
fn an_unloaded_owner_can_return_and_item_pickup_is_independent_of_the_thrower() {
    let mut g = Game::new();
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:bread'},Owner:[I;1,1,1,1],Thrower:[I;1,2,3,4]}");
    g.ok("summon tnt ~ ~ ~ {owner:[I;1,2,3,4]}");
    g.ok("summon arrow ~ ~ ~ {Owner:[I;4,3,2,1]}");
    g.reload();
    let mut inv = Inventory::default();
    assert!(g.entities.pick_up_items_by(PlayerId::HOST, FEET, &mut inv).is_empty());
    assert!(g.ok("execute as @e[type=item] on origin run data get entity @s UUID").is_empty());
    g.ok("summon snowball ~ ~ ~ {UUID:[I;1,2,3,4]}");
    let id = g.ok("data get entity @e[type=snowball,limit=1] UUID");
    let id = id.split_once(": ").unwrap().1;
    g.check("item", "Thrower", id);
    g.check("tnt", "owner", id);
    assert!(g.ok("execute as @e[type=item] on origin if entity @s[type=snowball]").starts_with("Test passed"));
    assert!(
        g.ok("execute as @e[type=tnt] on origin run data get entity @s UUID").is_empty(),
        "TNT needs a living owner"
    );
    g.ok("data remove entity @e[type=item,limit=1] Owner");
    g.check("item", "Thrower", id);
    assert_eq!(g.entities.pick_up_items_by(PlayerId::HOST, FEET, &mut inv).len(), 1);
    g.ok("summon cow 12 150 12 {UUID:[I;4,3,2,1]}");
    assert!(g.ok("execute as @e[type=arrow] on origin if entity @s[type=cow]").starts_with("Test passed"));
    g.reload();
    assert_ne!(g.entities.mobs[0].uid, 0);
    assert_eq!(g.entities.arrows[0].shooter, Some(g.entities.mobs[0].uid));
    g.ok("data remove entity @e[type=arrow,limit=1] Owner");
    g.reload();
    assert_eq!(g.entities.arrows[0].shooter, None);
    assert!(g.ok("execute as @e[type=arrow] on origin run data get entity @s UUID").is_empty());
}

#[test]
fn a_late_player_can_pick_up_their_item_before_the_first_entity_tick() {
    let mut g = Game::new();
    let bo = commands::offline_uuid("Bo");
    g.ok(&format!("summon item ~ ~ ~ {{Item:{{id:'minecraft:bread'}},Owner:'{bo}'}}"));
    g.ok("data modify entity @e[type=item,limit=1] Thrower set from entity @s UUID");
    g.reload();
    assert!(!g.host.pick_up_items(&mut g.entities), "the thrower isn't the pickup owner");
    let mut guest = PlayerSession::new(PlayerId(4), FEET);
    guest.profile_uuid = voxelcraft::waypoints::player_uuid("Bo");
    assert!(guest.profile_uuid.to_string() == bo, "the guest must match the saved pickup owner");
    assert!(guest.pick_up_items(&mut g.entities));
    assert!(g.entities.items.is_empty());
    assert_eq!(guest.inventory.get(0), Some(Stack::new(Item::BREAD, 1)));
}

#[test]
fn a_saved_pickup_owner_cannot_be_impersonated_by_reusing_the_player_number() {
    let mut g = Game::new();
    // Use the supplied profile, even if the displayed name ("Ada")
    // would have produced a different offline UUID.
    g.host.profile_uuid = voxelcraft::waypoints::player_uuid("Prior");
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:bread'}}");
    g.ok("data modify entity @e[type=item,limit=1] Owner set from entity @s UUID");
    assert_eq!(g.entities.items[0].owner, Some(PlayerId::HOST));
    let profile = g.host.profile_uuid;
    let own = g.ok("data get entity @s UUID");
    assert!(g.ok(&format!("data get entity {profile} UUID")) == own, "profile lookup must find the caller");
    g.err(&format!("data get entity {} UUID", commands::offline_uuid("Ada")));
    g.reload();
    let mut new_host = PlayerSession::new(PlayerId::HOST, FEET);
    new_host.profile_uuid = voxelcraft::waypoints::player_uuid("Cy");
    assert!(!new_host.pick_up_items(&mut g.entities));
    g.host.id = PlayerId(7);
    assert!(g.host.pick_up_items(&mut g.entities));
}

#[test]
fn merging_items_compares_profiles_when_a_saved_player_number_has_changed() {
    let mut g = Game::new();
    let ada = voxelcraft::waypoints::player_uuid("Ada");
    let cy = voxelcraft::waypoints::player_uuid("Cy");
    for (profile, id) in [(ada, PlayerId::HOST), (cy, PlayerId::HOST), (ada, PlayerId(7))] {
        g.host.id = id;
        g.host.profile_uuid = profile;
        g.ok(&format!("summon item ~ ~ ~ {{Item:{{id:'minecraft:bread'}},Owner:'{profile}'}}"));
    }
    voxelcraft::entity::item::merge(&mut g.entities.items);
    assert_eq!(g.entities.items.len(), 2);
    assert!(g.host.pick_up_items(&mut g.entities));
    assert_eq!(g.host.inventory.get(0), Some(Stack::new(Item::BREAD, 2)));
    assert_eq!(g.entities.items.len(), 1);
    let mut new_host = PlayerSession::new(PlayerId::HOST, FEET);
    new_host.profile_uuid = cy;
    assert!(new_host.pick_up_items(&mut g.entities));
    assert!(g.entities.items.is_empty());
}

#[test]
fn command_references_follow_a_returning_profile_across_saves_and_reused_numbers() {
    use voxelcraft::entity::trident::Owner;
    use voxelcraft::waypoints::player_uuid;

    let mut g = Game::new();
    let bo = player_uuid("Bo");
    for kind in [
        "arrow",
        "trident",
        "snowball",
        "fireball",
        "firework_rocket",
        "splash_potion",
        "area_effect_cloud",
        "ender_pearl",
    ] {
        g.ok(&format!("summon {kind} ~ ~ ~ {{Owner:'{bo}'}}"));
    }
    g.ok(&format!("summon tnt ~ ~ ~ {{owner:'{bo}'}}"));
    g.ok(&format!("summon item ~ ~ ~ {{Item:{{id:'minecraft:bread'}},Owner:'{bo}',Thrower:'{bo}'}}"));
    g.reload();
    let check = |e: &Entities, id: Option<PlayerId>| {
        assert_eq!(e.arrows[0].owner, id);
        assert_eq!(e.arrows[0].from_player, id.is_some());
        assert_eq!(e.arrows[0].shooter, None);
        assert_eq!(e.tridents[0].owner, id.map(Owner::Player));
        assert_eq!(e.thrown[0].owner, id);
        assert_eq!(e.fireballs[0].owner, id.map(Owner::Player));
        assert_eq!(e.fireworks[0].owner, id);
        assert_eq!(e.potions[0].owner, id);
        assert_eq!(e.clouds[0].owner, id);
        assert_eq!(e.pearls[0].owner, id);
        assert_eq!(e.tnt[0].owner, id.map(Owner::Player));
        assert_eq!(e.items[0].owner, id);
        assert_eq!(e.items[0].thrower, id.map(Owner::Player));
    };
    let cy = player_uuid("Cy");
    g.entities.refresh_player_references([(cy, PlayerId(4))]);
    check(&g.entities, None);
    g.entities.refresh_player_references([(bo, PlayerId(4))]);
    check(&g.entities, Some(PlayerId(4)));
    // A player-owned pearl is now saved with that player, not with
    // the level's unowned pearls.
    let mut pearls = voxelcraft::entity::saved_projectiles::OwnedPearls::default();
    let saved = pearls.save(&g.entities, Dimension::Overworld, PlayerId(4)).unwrap();
    g.reload();
    assert!(g.entities.pearls.is_empty());
    pearls.load(&saved, PlayerId(4));
    pearls.sync(&mut g.entities, Dimension::Overworld, |_| true);
    g.entities.refresh_player_references([(cy, PlayerId(4))]);
    check(&g.entities, None);
    g.entities.refresh_player_references([(cy, PlayerId(4)), (bo, PlayerId(7))]);
    check(&g.entities, Some(PlayerId(7)));
    g.ok("data remove entity @e[type=arrow,limit=1] Owner");
    g.entities.refresh_player_references([(bo, PlayerId(7))]);
    assert_eq!(g.entities.arrows[0].owner, None);
}

#[test]
fn owner_references_drive_execute_on_origin_and_survive_reloading() {
    use voxelcraft::entity::trident::Owner;
    let mut g = Game::new();
    // No ticks and no earlier scores to assign an identity to either mob.
    g.ok("summon cow");
    g.ok("summon pig");
    let id = commands::offline_uuid("Ada");
    g.ok(&format!("summon arrow ~ ~ ~ {{Owner:'{id}'}}"));
    g.ok("summon trident ~ ~ ~ {LeftOwner:1b}");
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:bread'},PickupDelay:30s}");
    g.ok("summon tnt");
    g.ok("summon shulker_bullet");
    g.ok("summon splash_potion ~ ~ ~ {LeftOwner:1b}");
    for (id, field) in [("item", "Thrower"), ("tnt", "owner"), ("trident", "Owner"), ("shulker_bullet", "Owner")] {
        g.ok(&format!("data modify entity @e[type={id},limit=1] {field} set from entity @e[type=pig,limit=1] UUID"));
    }
    for (id, field) in [("item", "Owner"), ("splash_potion", "Owner"), ("shulker_bullet", "Target")] {
        g.ok(&format!("data modify entity @e[type={id},limit=1] {field} set from entity @s UUID"));
    }
    let pig = g.entities.mobs[1].uid;
    assert_ne!(pig, 0);
    assert_ne!(pig, g.entities.mobs[0].uid);
    assert_eq!(g.entities.items[0].thrower, Some(Owner::Mob(pig)));
    g.ok("scoreboard objectives add trace dummy");
    g.ok("scoreboard players set @e[type=pig] trace 19");
    g.reload();
    g.check("trident", "LeftOwner", "1b");
    g.check("splash_potion", "LeftOwner", "1b");
    g.check("item", "PickupDelay", "30s");
    assert_eq!(g.entities.items[0].owner, Some(PlayerId::HOST));
    assert_eq!(g.entities.items[0].thrower, Some(Owner::Mob(pig)));
    let who = g.ok("data get entity @s UUID");
    let target = g.ok("data get entity @e[type=shulker_bullet,limit=1] Target");
    assert!(target.ends_with(who.split_once(": ").unwrap().1));
    for id in ["item", "tnt", "trident", "shulker_bullet"] {
        let query = format!("execute as @e[type={id}] on origin if score @s trace matches 19");
        assert_eq!(g.ok(&query), "Test passed", "{id}");
    }
    for id in ["arrow", "splash_potion"] {
        let query = format!("execute as @e[type={id}] on origin if entity @s[type=player]");
        assert!(g.ok(&query).contains("Test passed"), "{id}");
    }
}

#[test]
fn rockets_and_fireballs_keep_left_owner_independent_of_the_owner_uuid() {
    let mut g = Game::new();
    let kinds = ["firework_rocket", "small_fireball", "fireball"];
    for kind in kinds {
        g.ok(&format!("summon {kind} ~ ~ ~ {{Owner:[I;1,2,3,4],LeftOwner:1b}}"));
        g.check(kind, "LeftOwner", "1b");
    }

    // Java 26.4.1 Projectile stores the flag even if the shooter isn't loaded.
    g.reload();
    for kind in kinds {
        let target = format!("@e[type={kind},limit=1]");
        let get = format!("data get entity {target} LeftOwner");
        g.check(kind, "LeftOwner", "1b");
        g.ok(&format!("data merge entity {target} {{LeftOwner:0b}}"));
        assert_eq!(g.err(&get), "Found no elements matching LeftOwner");
        g.check(kind, "Owner", "[I; 1, 2, 3, 4]");

        g.ok(&format!("data merge entity {target} {{LeftOwner:2}}"));
        g.check(kind, "LeftOwner", "1b");
        g.ok(&format!("data remove entity {target} Owner"));
        assert_eq!(g.err(&format!("data get entity {target} Owner")), "Found no elements matching Owner");
        g.check(kind, "LeftOwner", "1b");
        g.ok(&format!("data remove entity {target} LeftOwner"));
        assert_eq!(g.err(&get), "Found no elements matching LeftOwner");
    }
}

#[test]
fn commands_see_rockets_and_small_fireballs_clear_their_shooter_on_tick() {
    let mut g = Game::new();
    g.ok("summon pig 5 150 5 {UUID:[I;1,2,3,4],NoAI:1b}");
    g.ok("summon firework_rocket 12 151 5 {Owner:[I;1,2,3,4],LifeTime:40}");
    g.ok("summon small_fireball 12 151 6 {Owner:[I;1,2,3,4],LeftOwner:0b}");
    let kinds = ["firework_rocket", "small_fireball"];
    for kind in kinds {
        let get = format!("data get entity @e[type={kind},limit=1] LeftOwner");
        assert_eq!(g.err(&get), "Found no elements matching LeftOwner");
    }
    g.tick();
    for kind in kinds {
        g.check(kind, "LeftOwner", "1b");
        let query = format!("execute as @e[type={kind}] on origin if entity @s[type=pig]");
        assert_eq!(g.ok(&query), "Test passed. Count: 1", "{kind}");
    }
}

#[test]
fn commanded_arrow_hits_a_mob_with_its_base_damage_after_reload() {
    let mut g = Game::new();
    for x in 5..=12 {
        g.world.set_block(IVec3::new(x, 149, 5), Block::STONE);
    }
    g.ok("summon pig 10.5 150 5.5");
    g.ok("summon arrow 7.5 150.65 5.5 {Motion:[1d,0d,0d],Rotation:[45f,10f],damage:6.5d}");
    g.ok("summon trident 6 151 8 {Rotation:[90f,0f]}");
    g.reload();
    g.check("trident", "Rotation[0]", "90.0f");
    g.check("arrow", "Rotation[0]", "45.0f");
    let mut hit = false;
    for _ in 0..4 {
        hit |= g
            .tick()
            .iter()
            .any(|e| matches!(e, EntityEvent::MobShot { kind: MobKind::Pig, player_kill: false, owner: None, .. }));
    }
    assert!(hit);
    assert!(g.entities.arrows.is_empty());
    let pig = g.entities.mobs.iter().find(|m| m.kind == MobKind::Pig).unwrap();
    assert_eq!(pig.health, 3.0);
}

#[test]
fn summoned_objects_keep_their_flags_alongside_pose_and_equipment() {
    let mut g = Game::new();
    g.ok("summon armor_stand ~ ~ ~ {Small:1b,Pose:{RightArm:[-90f,0f,0f]},Silent:1b,Invisible:1b,Glowing:1b,PortalCooldown:21,equipment:{head:{id:'minecraft:diamond_helmet'}}}");
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:bread'},Invulnerable:1b}");
    g.ok("summon oak_boat ~ ~ ~ {Invulnerable:1b}");
    g.ok("summon experience_orb ~ ~ ~ {Value:6s,Invulnerable:1b}");
    g.ok("summon ender_dragon ~ ~ ~ {NoAI:1b,Silent:1b,Invulnerable:1b}");
    g.reload();
    for flag in ["Silent", "Small", "Glowing", "Invisible"] {
        g.check("armor_stand", flag, "1b");
    }
    g.check("armor_stand", "PortalCooldown", "21");
    g.check("armor_stand", "Pose.RightArm[0]", "-90.0f");
    g.check("armor_stand", "equipment.head.id", "\"minecraft:diamond_helmet\"");
    g.check("ender_dragon", "NoAI", "1b");
    g.check("ender_dragon", "Silent", "1b");
    for id in ["item", "oak_boat", "experience_orb", "ender_dragon"] {
        g.check(id, "Invulnerable", "1b");
        g.err(&format!("damage @e[type={id},limit=1] 10"));
    }
    g.ok("data remove entity @e[type=oak_boat,limit=1] Invulnerable");
    g.ok("damage @e[type=oak_boat,limit=1] 10");
    assert!(g.entities.minecarts.is_empty());
}

#[test]
fn bypass_damage_reaches_fixed_protected_and_marker_entities() {
    for cause in ["generic_kill", "out_of_world"] {
        let mut g = Game::new();
        g.ok("summon minecart ~ ~ ~ {Invulnerable:1b}");
        g.ok("summon item_frame ~ ~ ~ {Invulnerable:1b,Fixed:1b,Item:{id:'minecraft:apple'}}");
        g.ok("summon armor_stand ~ ~ ~ {Invisible:1b,Marker:1b,Invulnerable:1b}");
        g.ok("summon end_crystal ~ ~ ~ {Invulnerable:1b}");
        g.ok("summon ender_dragon ~ ~ ~ {Invulnerable:1b}");
        for id in ["minecart", "item_frame", "end_crystal", "ender_dragon"] {
            g.err(&format!("damage @e[type={id},limit=1] 5"));
            g.ok(&format!("damage @e[type={id},limit=1] 5 {cause}"));
        }
        // Java's ArmorStand.hurtServer removes it and returns false.
        g.err(&format!("damage @e[type=armor_stand,limit=1] 5 {cause}"));
        assert!(g.entities.minecarts.is_empty() && g.entities.decor.is_empty());
        assert!(g.tick().iter().any(|e| matches!(e, EntityEvent::Explosion { .. })));
    }
}

#[test]
fn damage_respects_health_and_immunity_and_removes_multiple_targets_safely() {
    let mut g = Game::new();
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:bread'},Health:3s}");
    g.ok("summon experience_orb ~ ~ ~ {Value:20s,Health:3s}");
    g.ok("summon mannequin ~ ~ ~ {Health:3f}");
    g.ok("summon item_frame ~ ~ ~ {Fixed:1b}");
    g.ok("summon armor_stand ~ ~ ~ {Marker:1b}");
    g.ok("summon oak_boat ~ ~ ~");
    for (id, health) in [("item", "1s"), ("experience_orb", "1s"), ("mannequin", "1.0f")] {
        g.ok(&format!("damage @e[type={id},limit=1] 2"));
        g.check(id, "Health", health);
    }
    g.err("damage @e[type=armor_stand,limit=1] 1 arrow");
    g.err("damage @e[type=item_frame,limit=1] 1");
    g.ok("damage @e[type=oak_boat,limit=1] 4");
    assert_eq!(g.entities.minecarts.len(), 1);
    g.ok("damage @e[type=oak_boat,limit=1] 1");
    assert!(g.entities.minecarts.is_empty());
    assert_eq!(g.entities.items.len(), 2);
    g.ok("execute as @e[type=item] run damage @s 10");
    assert!(g.entities.items.is_empty());
    g.ok("summon end_crystal ~ ~ ~ {Invulnerable:1b}");
    g.err("damage @e[type=end_crystal,limit=1] 1");
    g.ok("data merge entity @e[type=end_crystal,limit=1] {Invulnerable:0b}");
    g.ok("damage @e[type=end_crystal,limit=1] 1");
    assert!(g.tick().iter().any(|e| matches!(e, EntityEvent::Explosion { power, .. } if *power == 6.)));
    assert!(g.entities.crystals.list.is_empty());
}

#[test]
fn dragon_fireballs_follow_their_shooter_when_a_reload_reuses_another_dragons_number() {
    use voxelcraft::entity::passing::Passing;

    let mut g = Game::new();
    g.ok("summon ender_dragon 25 150 8 {UUID:[I;1,2,3,4],NoAI:1b}");
    g.ok("summon ender_dragon 8 150 8 {UUID:[I;5,6,7,8],NoAI:1b}");
    // Both shots are inside the second dragon. Only its own should pass through.
    g.ok("summon dragon_fireball 8 151 8 {Owner:[I;1,2,3,4],Tags:[other]}");
    g.ok("summon dragon_fireball 8 151 8 {Owner:[I;5,6,7,8],Tags:[own]}");
    g.reload();
    g.entities.remove_targets(vec![Key::Passing(Passing::Dragon(0))]);
    g.reload();
    g.tick();
    assert_eq!(g.entities.wild_dragons.fireballs.len(), 1);
    g.check("dragon_fireball", "Tags[0]", "\"own\"");
    assert!(
        g.ok("execute as @e[type=dragon_fireball] on origin if entity @s[type=ender_dragon]")
            .starts_with("Test passed")
    );
}

#[test]
fn dragon_fireballs_can_cross_a_portal_before_or_after_their_owner_is_summoned() {
    let mut from = Game::new();
    let dragon = "summon ender_dragon 8 150 8 {UUID:[I;1,2,3,4],NoAI:1b}";
    from.ok(dragon);
    from.ok("summon dragon_fireball 8 151 8 {Owner:[I;1,2,3,4]}");
    from.world.set_block(IVec3::new(8, 151, 8), Block::NETHER_PORTAL);
    let (gone, _) = from.entities.portal_departures(&from.world, true, &mut Default::default());
    assert_eq!(gone.len(), 1);
    assert_eq!(from.entities.wild_dragons.dragons.len(), 1);
    for owner_first in [true, false] {
        let mut to = Game::new();
        // An unrelated resident has the source dragon's number.
        to.ok("summon ender_dragon 25 150 8 {NoAI:1b}");
        if owner_first {
            to.ok(dragon);
        }
        to.entities.arrive(&gone[0].batch, DVec3::new(8., 151., 8.), None, 0., false);
        if !owner_first {
            assert!(to.entities.wild_dragons.fireballs[0].save()[12].is_null());
            to.reload();
            to.ok(dragon);
        }
        to.check("dragon_fireball", "PortalCooldown", "300");
        to.tick();
        assert_eq!(to.entities.wild_dragons.fireballs.len(), 1, "owner first: {owner_first}");
    }
}

#[test]
fn vehicles_items_crystals_and_decorations_keep_their_contents() {
    let mut g = Game::new();
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:diamond',count:4},PickupDelay:40s,Age:13s,Health:20s}");
    g.ok("summon experience_orb ~ ~ ~ {Value:7s,Count:4,Health:12s,Age:-21s}");
    g.ok("summon end_crystal ~ ~ ~ {ShowBottom:0b,beam_target:[I;1,152,3]}");
    g.ok("summon armor_stand ~ ~ ~ {Rotation:[30f,0f],equipment:{head:{id:'minecraft:diamond_helmet'}}}");
    g.ok("summon glow_item_frame ~ ~ ~ {Item:{id:'minecraft:apple',count:4},Facing:5b,ItemRotation:11b}");
    g.ok("summon painting ~ ~ ~ {variant:'minecraft:kebab',facing:1b}");
    g.ok("summon cushion ~ ~ ~ {color:'light_blue'}");
    g.ok("summon bamboo_chest_raft ~ ~ ~ {Items:[{Slot:26b,id:'minecraft:bread',count:3}]}");
    g.ok("summon ender_dragon ~ ~ ~ {Health:120f,DragonPhase:4,Tags:[free],PortalCooldown:31}");
    g.reload();
    assert_eq!(g.entities.items[0].stack.count, 4);
    g.check("item", "PickupDelay", "40s");
    g.check("item", "Health", "20s");
    g.check("item", "Age", "13s");
    g.check("experience_orb", "Health", "12s");
    g.check("experience_orb", "Age", "-21s");
    assert_eq!((g.entities.orbs[0].value, g.entities.orbs[0].count), (7, 4));
    let crystal = &g.entities.crystals.list[0];
    assert!(!crystal.show_bottom);
    assert_eq!(crystal.beam, Some(IVec3::new(1, 152, 3)));
    assert_eq!(g.entities.decor[0].armor[0].unwrap().item, Item::armor(ArmorPiece::Helmet, ArmorMaterial::Diamond));
    assert_eq!(g.entities.decor[0].yaw, 30.);
    let frame = &g.entities.decor[1];
    assert_eq!(frame.kind, DecorKind::Frame { glow: true });
    assert_eq!((frame.item.unwrap().count, frame.facing, frame.rotation), (1, IVec3::X, 3));
    g.check("painting", "variant", "\"minecraft:kebab\"");
    assert_eq!(g.entities.minecarts[0].kind, CartKind::Cushion { colour: 3 });
    assert_eq!(g.entities.minecarts[1].slots[26].unwrap().count, 3);
    g.check("ender_dragon", "Health", "120.0f");
    g.check("ender_dragon", "DragonPhase", "4");
    g.check("ender_dragon", "Tags[0]", "\"free\"");
    g.check("ender_dragon", "PortalCooldown", "31");
}

#[test]
fn never_despawn_and_never_pick_up_are_distinct_item_settings() {
    let mut g = Game::new();
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:stick'},Age:-32768s,Tags:[aged]}");
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:stick'},PickupDelay:32767s,Tags:[locked]}");
    g.ok("summon item ~ ~ ~ {Item:{id:'minecraft:stick'},PickupDelay:41s}");
    g.reload();
    g.tick();
    assert_eq!(g.entities.items.len(), 3, "special items must not merge");
    assert!(g.ok("data get entity @e[tag=aged,limit=1] Age").ends_with("-32768s"));
    assert!(g.ok("data get entity @e[tag=locked,limit=1] PickupDelay").ends_with("32767s"));
    assert_eq!(g.entities.items[2].pickup_delay, 2.);
}

#[test]
fn dispensers_skip_a_locked_stand_and_the_equipped_shield_survives_reload() {
    use voxelcraft::world::redstone_blocks as r;
    let mut g = Game::new();
    g.ok("summon armor_stand ~ ~ ~ {ShowArms:1b,DisabledSlots:32}");
    g.ok("summon armor_stand ~ ~ ~ {ShowArms:1b,DisabledSlots:2097152}");
    let dispenser = FEET.floor().as_ivec3() - IVec3::X;
    g.world.set_block(dispenser, r::dispenser(2, false)); // east
    let shield = Stack::new(Item::SHIELD, 1);
    // The first pulse equips the second stand. Once its off hand is
    // occupied, the next shield must come out as a dropped item.
    for dropped in [0, 1] {
        g.world.chest_mut(dispenser).unwrap().slots[0] = Some(shield);
        g.world.set_block(dispenser - IVec3::Z, r::REDSTONE_BLOCK);
        for _ in 0..5 {
            g.world.tick_redstone();
            g.world.tick_automation_entities_with(&mut g.entities, &mut []);
        }
        assert_eq!(g.world.chest(dispenser).unwrap().slots[0], None);
        assert_eq!(g.entities.items.len(), dropped);
        g.world.set_block(dispenser - IVec3::Z, Block::AIR);
        g.world.tick_redstone();
    }
    assert_eq!(g.entities.items[0].stack, shield);
    g.reload();
    let hand = |bits| {
        let stand = g.entities.decor.iter().find(|d| d.settings().disabled_slots == bits).unwrap();
        stand.settings().hands[1]
    };
    assert_eq!(hand(1 << 5), None);
    assert_eq!(hand(1 << (5 + 16)), Some(shield));
}

#[test]
fn mannequin_pose_and_equipment_affect_the_hit_box_and_survive_real_hits() {
    let mut g = Game::new();
    g.ok("summon mannequin ~ ~ ~ {pose:'crouching',main_hand:'left',immovable:1b,description:'A, B; C',Rotation:[45f,-10f],hidden_layers:['jacket','hat'],Health:3f,equipment:{offhand:{id:'minecraft:bread'}}}");
    g.ok("item replace entity @e[type=mannequin] weapon.mainhand with diamond_sword");
    g.ok("item replace entity @e[type=mannequin] armor.head with diamond_helmet");
    g.ok("summon oak_chest_boat 5.5 150 8.5");
    g.ok("item replace entity @e[type=oak_chest_boat] container.26 from entity @e[type=mannequin,limit=1] weapon.offhand");
    g.err("item replace entity @e[type=oak_chest_boat] container.27 with apple");
    g.reload();
    g.check("mannequin", "pose", "\"crouching\"");
    g.check("mannequin", "description", "\"A, B; C\"");
    g.check("mannequin", "Rotation[1]", "-10.0f");
    g.check("mannequin", "main_hand", "\"left\"");
    g.check("mannequin", "hidden_layers[1]", "\"hat\"");
    g.check("mannequin", "equipment.mainhand.id", "\"minecraft:diamond_sword\"");
    g.check("mannequin", "equipment.head.id", "\"minecraft:diamond_helmet\"");
    assert_eq!(g.entities.minecarts[0].slots[26].unwrap().item, Item::BREAD);
    let d = &g.entities.decor[0];
    assert_eq!(d.kind, DecorKind::Mannequin);
    assert_eq!(d.living_shape().height, 1.5);
    let high = FEET + DVec3::new(0., 1.7, 2.);
    assert!(g.entities.decor_ray(high, DVec3::NEG_Z, 4.).is_none());
    g.tick();
    assert_eq!(g.entities.decor[0].pos, FEET);
    g.ok("item replace entity @e[type=mannequin] armor.head with stick");
    g.ok("data merge entity @e[type=mannequin,limit=1] {pose:'standing',hide_description:1b}");
    for _ in 0..2 {
        let (_, hit) = g.entities.hurt_decor(high, DVec3::NEG_Z, 4., false).unwrap();
        assert_eq!(hit, Effect::HurtMannequin);
        // Like any LivingEntity, a mannequin refuses an equal hit for ten ticks.
        assert_eq!(g.entities.hurt_decor(high, DVec3::NEG_Z, 4., false).unwrap().1, Effect::Refused);
        for _ in 0..10 {
            g.tick();
        }
    }
    g.check("mannequin", "Health", "1.0f");
    let (_, hit) = g.entities.hurt_decor(high, DVec3::NEG_Z, 4., false).unwrap();
    assert_eq!(hit, Effect::Broken(DecorKind::Mannequin));
    assert!(g.entities.decor.is_empty());
    assert!(g.entities.items.is_empty(), "LivingEntity.dropEquipment is empty for a mannequin");
}

#[test]
fn small_stands_use_arms_and_slot_locks_and_markers_cannot_be_punched() {
    let mut g = Game::new();
    g.ok(
        "summon armor_stand ~ ~ ~ {Small:1b,ShowArms:1b,NoBasePlate:1b,Pose:{RightArm:[-90f,0f,0f]},DisabledSlots:256}",
    );
    let mut inv = Inventory::default();
    inv.slots[0] = Some(Stack::new(Item::STICK, 2));
    let eye = FEET + DVec3::new(0., 0.6, 2.);
    let use_stand = |g: &mut Game, inv: &mut Inventory, slot| {
        g.entities.use_decor(eye, DVec3::NEG_Z, 4., inv, slot, false).unwrap().1
    };
    assert!(g.entities.decor_ray(eye + DVec3::Y, DVec3::NEG_Z, 4.).is_none());
    assert_eq!(use_stand(&mut g, &mut inv, 0), Effect::Equipped(Some(Item::STICK)));
    assert_eq!(inv.slots[0].unwrap().count, 1);
    g.reload();
    assert_eq!(use_stand(&mut g, &mut inv, 1), Effect::Refused);
    g.check("armor_stand", "Pose.RightArm[0]", "-90.0f");
    g.check("armor_stand", "equipment.mainhand.id", "\"minecraft:stick\"");
    g.ok("data merge entity @e[type=armor_stand,limit=1] {DisabledSlots:0}");
    assert_eq!(use_stand(&mut g, &mut inv, 1), Effect::Equipped(None));
    assert_eq!(inv.slots[1].unwrap().item, Item::STICK);
    g.ok("data merge entity @e[type=armor_stand,limit=1] {Marker:1b}");
    assert!(g.entities.decor_ray(eye, DVec3::NEG_Z, 4.).is_none());
    g.ok("kill @e[type=armor_stand]");
    assert!(g.entities.decor.is_empty());
}

#[test]
fn frames_obey_fixed_and_drop_chance_and_knots_require_fences() {
    let mut g = Game::new();
    g.ok("summon item_frame ~ ~ ~ {Fixed:1b,Facing:3b,ItemDropChance:0f,Item:{id:'minecraft:bread'}}");
    g.ok("item replace entity @e[type=item_frame] container.0 with diamond 3");
    g.reload();
    let eye = FEET + DVec3::new(0., 0.5, 2.);
    let punch = |g: &mut Game| g.entities.hurt_decor(eye, DVec3::NEG_Z, 4., false).unwrap().1;
    assert_eq!(punch(&mut g), Effect::Refused);
    assert_eq!(g.entities.decor[0].item.unwrap(), Stack::new(Item::DIAMOND, 1));
    let fence = IVec3::new(6, 150, 8);
    g.world.set_block(fence, Block::OAK_FENCE);
    g.ok("summon leash_knot 6 150 8 {Tags:[tied]}");
    g.ok("summon leash_knot 10 150 8");
    assert!(g.entities.has_fence_knot(fence));
    assert!(g.entities.has_fence_knot(IVec3::new(10, 150, 8)));
    for _ in 0..101 {
        g.tick();
    }
    assert!(g.entities.has_fence_knot(fence));
    assert!(!g.entities.has_fence_knot(IVec3::new(10, 150, 8)));
    g.ok("kill @e[tag=tied]");
    assert!(!g.entities.has_fence_knot(fence));
    g.ok("data merge entity @e[type=item_frame,limit=1] {Fixed:0b}");
    assert_eq!(punch(&mut g), Effect::ItemRemoved { glow: false });
    assert!(g.entities.items.is_empty());
    assert_eq!(punch(&mut g), Effect::Broken(DecorKind::Frame { glow: false }));
    assert_eq!(g.entities.items[0].stack.item, Item::ITEM_FRAME);
}

#[test]
fn projectile_slots_and_the_tnt_model_are_independent_of_the_entity_type() {
    let mut g = Game::new();
    g.ok("summon tnt ~ ~ ~ {block_state:'minecraft:glowstone',fuse:50s,explosion_power:2f}");
    g.ok("summon fireball ~ ~ ~ {Item:{id:'minecraft:bread'},ExplosionPower:2b}");
    g.ok("summon spectral_arrow ~ ~ ~ {pickup:1b,inGround:1b}");
    g.ok("summon trident");
    g.check("fireball", "Item.id", "\"minecraft:bread\"");
    g.ok("item replace entity @e[type=fireball] container.0 with diamond");
    g.ok("item replace entity @e[type=spectral_arrow] container.0 from entity @e[type=fireball,limit=1] container.0");
    g.ok("item replace entity @e[type=trident] container.0 with stick");
    g.reload();
    g.check("spectral_arrow", "item.id", "\"minecraft:diamond\"");
    g.check("trident", "item.id", "\"minecraft:stick\"");
    g.check("fireball", "Item.id", "\"minecraft:diamond\"");
    g.check("fireball", "ExplosionPower", "2b");
    g.check("tnt", "block_state", "\"minecraft:glowstone\"");
    g.check("tnt", "fuse", "50s");
    assert_eq!(g.entities.tnt[0].block, Block::GLOWSTONE);
    assert_eq!(g.entities.collect_arrow_stacks(FEET), [Stack::new(Item::DIAMOND, 1)]);
}

#[test]
fn arrows_respect_pickup_modes_and_fangs_keep_their_warmup() {
    let mut g = Game::new();
    for pickup in 0..=2 {
        g.ok(&format!("summon arrow ~ ~ ~ {{pickup:{pickup}b,inGround:1b}}"));
    }
    g.ok("summon evoker_fangs ~ ~ ~ {Warmup:5,Rotation:[90f,0f]}");
    g.reload();
    let inv = Inventory::default();
    let arrows = g.entities.take_arrow_stacks(PlayerId::HOST, FEET, false, &inv);
    assert_eq!(arrows, [Stack::new(Item::ARROW, 1)]);
    assert_eq!(g.entities.arrows.len(), 2);
    assert!(g.entities.take_arrow_stacks(PlayerId::HOST, FEET, true, &inv).is_empty());
    assert_eq!(g.entities.arrows.len(), 1);
    g.check("arrow", "pickup", "0b");
    g.check("evoker_fangs", "Warmup", "5");
    for _ in 0..5 {
        g.tick();
    }
    g.check("evoker_fangs", "Warmup", "0");
    for _ in 0..24 {
        g.tick();
    }
    assert!(g.entities.fangs.is_empty());
}

#[test]
fn falling_chest_loads_its_edited_inventory_only_after_landing() {
    let mut g = Game::new();
    let cell = IVec3::new(8, 148, 8);
    g.world.set_block(cell - IVec3::Y, Block::STONE);
    g.ok("summon falling_block 8.5 151 8.5 {BlockState:'minecraft:chest',TileEntityData:{CustomName:'A, B; C',Items:[{Slot:3b,id:'minecraft:diamond',count:4}]}}");
    g.ok("data modify entity @e[type=falling_block,limit=1] TileEntityData.Items[0].count set value 5");
    g.err("data merge entity @e[type=falling_block,limit=1] {BlockState:'minecraft:sand',Tags:[bad]}");
    g.err("execute if entity @e[tag=bad]");
    g.reload();
    g.check("falling_block", "TileEntityData.CustomName", "\"A, B; C\"");
    g.check("falling_block", "TileEntityData.Items[0].count", "5");
    assert!(g.world.chest(cell).is_none());
    for _ in 0..40 {
        g.world.tick_falling(0.05);
    }
    assert!(g.world.falling_blocks().is_empty());
    let slot = g.world.chest(cell).unwrap().slots[3].unwrap();
    assert_eq!((slot.item, slot.count), (Item::DIAMOND, 5));
    assert!(g.ok("data get block 8 148 8 CustomName").contains("A, B; C"));
}

#[test]
fn falling_block_settles_and_cancelled_one_leaves_the_floor_alone() {
    let mut g = Game::new();
    for x in [7, 9] {
        g.world.set_block(IVec3::new(x, 147, 8), Block::STONE);
    }
    g.ok("summon falling_block 7.5 151 8.5 {BlockState:'minecraft:glowstone',Time:5,Tags:[fall,one],HurtEntities:1b,FallHurtAmount:7f,FallHurtMax:4}");
    g.ok("summon falling_block 9.5 151 8.5 {BlockState:'minecraft:stone',CancelDrop:1b,DropItem:0b,Motion:[0d,-0.25d,0d]}");
    g.reload();
    g.check("falling_block", "Time", "5");
    assert!(g.ok("execute if entity @e[type=falling_block,tag=fall,tag=one]").starts_with("Test passed"));
    let mut impacts = Vec::new();
    for _ in 0..40 {
        g.world.tick_falling(0.05);
        for (cause, hits) in g.world.landing_impacts() {
            for &(cell, damage) in hits {
                impacts.push((cause.kind, cell, damage));
            }
        }
    }
    let kind = voxelcraft::simulation::damage::DamageType::FallingBlock;
    assert_eq!(impacts, [(kind, IVec3::new(7, 148, 8), 4.)]);
    assert!(g.world.falling_blocks().is_empty());
    assert_eq!(g.world.get_block(IVec3::new(7, 148, 8)), Some(Block::GLOWSTONE));
    assert_eq!(g.world.get_block(IVec3::new(9, 148, 8)), Some(Block::AIR));
}

#[test]
fn ominous_projectiles_use_their_item_configuration_at_the_spawner() {
    let mut g = Game::new();
    for item in [
        "id:'minecraft:splash_potion',components:{'minecraft:potion_contents':{potion:'minecraft:poison'}}",
        "id:'minecraft:firework_rocket'",
        "id:'minecraft:spectral_arrow'",
        "id:'minecraft:blue_egg'",
        "id:'minecraft:fire_charge'",
    ] {
        g.ok(&format!("summon ominous_item_spawner ~ ~ ~ {{item:{{{item}}},spawn_item_after_ticks:1L}}"));
    }
    g.reload();
    let rules = TrialRules { spawner_blocks: true, spawn_mobs: false, peaceful: false };
    g.entities.tick_trial(&mut g.world, &[], rules);
    assert!(g.entities.item_spawners.is_empty() && g.entities.items.is_empty());
    for id in ["splash_potion", "firework_rocket", "spectral_arrow", "egg", "small_fireball"] {
        let query = format!("execute if entity @e[type={id},distance=..0.5]");
        assert!(g.ok(&query).contains("Test passed"), "{id}");
    }
    assert_eq!(g.entities.potions[0].potion.info().id, "poison");
    assert!(g.entities.potions[0].vel.y < -24.);
    assert!(g.entities.arrows[0].velocity().y < -18.);
    g.check("firework_rocket", "ShotAtAngle", "1b");
    g.check("egg", "Item.id", "\"minecraft:blue_egg\"");
}

#[test]
fn tnt_cart_damage_keeps_the_first_cause_through_rehits_and_an_edited_fuse() {
    use voxelcraft::entity::trident::Owner;
    use voxelcraft::simulation::damage::Cause;

    let mut g = Game::new();
    g.ok("summon skeleton 14 150 14 {NoAI:1b}");
    g.entities.ensure_mob_ids();
    let player = Some(Owner::Player(PlayerId::HOST));
    for (source, by) in [
        ("in_fire by @e[type=skeleton,limit=1] from @s", player),
        ("explosion by @s from @e[type=skeleton,limit=1]", Some(Owner::Mob(g.entities.mobs[0].uid))),
        ("in_fire", None),
    ] {
        g.ok("summon tnt_minecart 10.5 150 8.5 {NoGravity:1b}");
        g.ok(&format!("damage @e[type=tnt_minecart,limit=1] 1 {source}"));
        let fuse = g.entities.minecarts[0].fuse.unwrap();
        g.ok("damage @e[type=tnt_minecart,limit=1] 1 explosion by @s");
        assert_eq!(g.entities.minecarts[0].fuse, Some(fuse));
        // MinecartTNT.primeFuse checks ignitionSource independently of the
        // fuse. Re-priming the same live entity cannot change the source.
        g.ok("data merge entity @e[type=tnt_minecart,limit=1] {fuse:-1}");
        assert_eq!(g.entities.minecarts[0].fuse, None);
        g.ok("damage @e[type=tnt_minecart,limit=1] 1 explosion by @s");
        assert!(g.entities.minecarts[0].fuse.is_some());
        g.ok("data merge entity @e[type=tnt_minecart,limit=1] {fuse:0,explosion_power:2f}");
        g.entities.tick_minecarts(&mut g.world, &[]);
        let (cause, credit) = g
            .tick()
            .into_iter()
            .find_map(|event| match event {
                EntityEvent::CartExplosion { cause, credit_player, power: 2., .. } => Some((cause, credit_player)),
                _ => None,
            })
            .unwrap();
        assert_eq!((cause.by, credit), (by, by == player));
        assert!(cause.tnt);
        match by {
            Some(Owner::Player(_)) => assert_eq!(cause.text, Cause::PLAYER_EXPLOSION.text),
            Some(Owner::Mob(_)) => assert_eq!(cause.text, "was blown up by a skeleton"),
            None => assert_eq!(cause, Cause::TNT),
        }
    }
}

#[test]
fn moving_blocks_use_their_settings_after_a_save_and_data_edits() {
    use voxelcraft::world::{rails, redstone_blocks};

    let mut g = Game::new();
    let rail = IVec3::new(8, 150, 11);
    g.world.set_block(rail - IVec3::Y, redstone_blocks::REDSTONE_BLOCK);
    g.world.set_block(rail, rails::with_power(rails::ACTIVATOR_RAIL, true));
    g.ok("summon command_block_minecart 8.5 150 11.5 {Command:'tag @s add ran',TrackOutput:0b}");
    g.ok("summon hopper_minecart 4.5 150 6.5 {Enabled:0b,Items:[{Slot:4b,id:'minecraft:bread',count:2}]}");
    g.ok("summon furnace_minecart 6.5 150 6.5 {Fuel:30s,PushX:1.25d,PushZ:-0.75d,FlippedRotation:1b}");
    g.ok("summon tnt_minecart 12.5 150 6.5 {fuse:20,explosion_power:2.5f,explosion_speed_factor:0f}");
    g.reload();
    g.check("command_block_minecart", "Command", "\"tag @s add ran\"");
    g.check("command_block_minecart", "TrackOutput", "0b");
    g.check("hopper_minecart", "Enabled", "0b");
    g.check("hopper_minecart", "Items[0].count", "2");
    g.ok("data merge entity @e[type=hopper_minecart,limit=1] {Enabled:1b}");
    assert!(!g.entities.minecarts[1].disabled);
    g.check("furnace_minecart", "Fuel", "30s");
    g.check("furnace_minecart", "FlippedRotation", "1b");
    assert_eq!(g.entities.minecarts[2].push, DVec3::new(1.25, 0., -0.75));
    g.check("tnt_minecart", "fuse", "20");
    g.check("tnt_minecart", "explosion_speed_factor", "0.0f");
    g.ok("data merge entity @e[type=tnt_minecart,limit=1] {fuse:0}");
    let mut exploded = false;
    for _ in 0..5 {
        g.world.tick_redstone();
        g.entities.tick_minecarts(&mut g.world, &[]);
        exploded |= g.tick().iter().any(|e| matches!(e, EntityEvent::CartExplosion { power: 2.5, .. }));
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut g.host }];
        let levels = vec![LevelRef { dimension: Dimension::Overworld, world: &mut g.world, entities: &mut g.entities }];
        Server::new(players, Dimension::Overworld, levels, &GameRules::default(), 7).run_command_blocks(0);
    }
    assert!(exploded);
    g.check("furnace_minecart", "Fuel", "25s");
    g.check("command_block_minecart", "SuccessCount", "1");
    g.ok("execute if entity @e[type=command_block_minecart,tag=ran]");
}

#[test]
fn timed_effects_and_moving_spawner_act_on_the_world_after_reload() {
    let mut g = Game::new();
    g.ok("summon tnt 6.5 150 8.5 {fuse:2s,explosion_power:2.5f}");
    g.ok("summon area_effect_cloud 8.5 150 8.5 {WaitTime:1,Duration:6,Radius:2f,RadiusPerTick:0.25f,RadiusOnUse:-0.5f,potion_contents:{potion:'minecraft:swiftness'}}");
    g.ok("summon ominous_item_spawner 5.5 151 8.5 {item:{id:'minecraft:bread',count:2},spawn_item_after_ticks:2L}");
    g.ok("summon spawner_minecart 9.5 150 8.5 {Delay:0s,SpawnCount:1s,SpawnRange:0s,MinSpawnDelay:200s,MaxSpawnDelay:200s,SpawnData:{entity:{id:'minecraft:pig'}}}");
    g.reload();
    g.check("tnt", "fuse", "2s");
    g.check("area_effect_cloud", "Duration", "6");
    assert_eq!(g.entities.clouds[0].potion.info().id, "swiftness");
    assert_eq!(g.entities.minecarts[0].shown_block(), (Some(Block::SPAWNER), 6));
    g.check("spawner_minecart", "SpawnData.entity.id", "\"minecraft:pig\"");
    g.ok("tp @e[type=spawner_minecart,limit=1] 12.5 150 8.5");
    let rules = TrialRules { spawner_blocks: true, spawn_mobs: false, peaceful: false };
    let mut exploded = false;
    for tick in 1..=7 {
        let events = g.tick();
        exploded |= events.iter().any(|ev| matches!(ev, EntityEvent::Explosion { power, .. } if *power == 2.5));
        g.entities.tick_trial(&mut g.world, &[], rules);
        if tick == 1 {
            assert_eq!(g.entities.clouds[0].radius, 2.25);
            assert_eq!(g.entities.count(MobKind::Pig), 1);
            let pig = g.entities.mobs.iter().find(|m| m.kind == MobKind::Pig).unwrap();
            assert!((pig.pos.x - 12.5).abs() < 0.5);
            g.check("spawner_minecart", "Delay", "200s");
        }
    }
    assert!(exploded && g.entities.tnt.is_empty());
    assert!(g.entities.clouds.is_empty());
    assert!(g.entities.item_spawners.is_empty());
    assert!(g.entities.items.iter().any(|e| e.stack.item == Item::BREAD && e.stack.count == 2));
    assert_eq!(g.entities.target_type(Key::Cart(0)), "spawner_minecart");
}
