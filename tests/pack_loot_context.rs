//! v1.8 Track 1: the loot context data packs see (DEF-05): built-in tables
//! a pack's table names, the gameplay tables a pack can now replace, a
//! death's killer, weapon and effects, the player's own fishing rod, the
//! block-entity copy functions, and advancement rewards that reach their
//! own player (LAN guests on the harness host included). See
//! `docs/verification/2026-12-07-v1.8-track-1-loot-context.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
mod common;

use common::{install, lock, pack, world_dir};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::advancement;
use voxelcraft::color::DyeColor;
use voxelcraft::commands::function::{FunctionLibrary, Functions};
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Server};
use voxelcraft::enchant::Enchantment;
use voxelcraft::entity::item::ItemEntity;
use voxelcraft::entity::{Entities, EntityEvent, MobKind, PlayerId, Rng};
use voxelcraft::inventory::{Inventory, Stack};
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::lan::Connection;
use voxelcraft::lan::headless::HeadlessHost;
use voxelcraft::loot_data::{EffectView, EntityView, Registries};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::loot::{LootRandom, Xoroshiro};
use voxelcraft::world::terrain::{Dimension, Generator};

fn empty_sky() -> rustc_hash::FxHashMap<IVec3, Arc<ChunkData>> {
    let mut saved = rustc_hash::FxHashMap::default();
    for y in 0..8 {
        saved.insert(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    }
    saved
}

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(1)), empty_sky(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

const AT: IVec3 = IVec3::new(1, 129, 1);

fn items(e: &Entities) -> Vec<(Item, u8)> {
    e.items.iter().map(|i| (i.stack.item, i.stack.count)).collect()
}

fn kinds(e: &Entities) -> Vec<Item> {
    let mut v: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
    v.sort_by_key(|i| i.0);
    v.dedup();
    v
}

fn one(item: Item) -> &'static str {
    match item {
        Item::DIAMOND => "minecraft:diamond",
        Item::EMERALD => "minecraft:emerald",
        Item::GOLD_INGOT => "minecraft:gold_ingot",
        Item::IRON_INGOT => "minecraft:iron_ingot",
        _ => unreachable!(),
    }
}

/// A pool of one `item` under `condition` (none when empty).
fn pool(item: Item, condition: &str) -> String {
    let condition = if condition.is_empty() { String::new() } else { format!(r#""condition":{condition},"#) };
    format!(r#"{{"rolls":1,{condition}"entries":[{{"type":"minecraft:item","name":"{}"}}]}}"#, one(item))
}

fn table(pools: &[String]) -> String {
    format!(r#"{{"pools":[{}]}}"#, pools.join(","))
}

#[test]
fn pack_conditions_follow_the_loaded_dimension_clock_and_edited_origin() {
    use serde_json::json;
    use voxelcraft::agent::PermissionLevel;
    use voxelcraft::datapack::game_loot;
    use voxelcraft::world::custom_dimension::Registry;

    let _held = lock();
    let dir = world_dir("pack-context", "environment");
    let checks = json!({"type":"all_of","terms":[
        {"type":"environment_attribute_check","attribute":"gameplay/fast_lava","value":true},
        {"type":"environment_attribute_check","attribute":"gameplay/water_evaporates","value":false},
        {"type":"environment_attribute_check","attribute":"gameplay/sky_light_level","value":7.5},
        {"type":"int_value_check","value":{"type":"from_float","input":"demo:light"},"test":7},
        {"type":"environment_attribute_check","attribute":"gameplay/snow_golem_melts","value":true},
        {"type":"environment_attribute_check","attribute":"visual/moon_phase","value":"full_moon"},
        {"type":"environment_attribute_check","attribute":"visual/fog_color","value":"#123456"},
        {"type":"environment_attribute_check","attribute":"audio/firefly_bush_sounds","value":true}
    ]})
    .to_string();
    let reward = pool(Item::DIAMOND, r#""demo:local""#);
    let rewards = table(std::slice::from_ref(&reward));
    let brush = format!(r#"{{"random_sequence":"demo:brush","pools":[{reward}]}}"#);
    pack(
        &dir,
        "environment",
        &[
            ("data/demo/predicate/local.json", &checks),
            (
                "data/demo/predicate/hot.json",
                r#"{"type":"environment_attribute_check","attribute":"gameplay/water_evaporates","value":true}"#,
            ),
            (
                "data/demo/context_float_provider/light.json",
                r#"{"type":"environment_attribute","attribute":"gameplay/sky_light_level"}"#,
            ),
            ("data/minecraft/loot_table/blocks/dirt.json", &rewards),
            ("data/minecraft/loot_table/entities/zombie.json", &rewards),
            ("data/minecraft/loot_table/chests/simple_dungeon.json", &rewards),
            ("data/minecraft/loot_table/archaeology/desert_well.json", &brush),
            ("data/demo/loot_table/local.json", &rewards),
        ],
    );
    let _manager = install(&dir);
    let loot = game_loot::registries().unwrap();
    assert!(loot.errors.is_empty(), "{:?}", loot.errors);
    let registry = Registry::from_text(
        &json!({"demo:ember":{
            "type":{"min_y":-64,"height":384,"logical_height":128,"coordinate_scale":1,
                "has_ceiling":false,"has_skylight":true,"has_ender_dragon_fight":false,
                "ambient_light":0.0,"infiniburn":"#minecraft:infiniburn_overworld",
                "monster_spawn_block_light_limit":0,"monster_spawn_light_level":7,
                "timelines":["minecraft:moon"],
                "attributes":{
                    "gameplay/fast_lava":{"modifier":"xor","argument":true},
                    "gameplay/sky_light_level":{"modifier":"multiply","argument":0.5},
                    "visual/fog_color":"#123456","audio/firefly_bush_sounds":true
                }},
            "generator":{"type":"noise","settings":"overworld","biome_source":{"type":"fixed","biome":"plains"}}
        }})
        .to_string(),
    )
    .unwrap();
    let custom = registry.custom()[0];
    let root = Generator::new(1);
    let make = |dimension| World::new_headless(Arc::new(root.sibling(dimension)), empty_sky(), 1);
    let mut level = make(custom);
    let block = IVec3::new(-1, 129, -1);
    let origin = DVec3::new(-0.1, 129.9, -0.9);
    let drop = |world: &mut World| world.pack_block_drops(block, Block::DIRT, Default::default()).unwrap();
    let chest = |world: &mut World| {
        world.structure_loot("simple_dungeon", Some(12), block).slots.into_iter().flatten().collect::<Vec<_>>()
    };
    let mut entities = Entities::new(2);
    let mut kill = |world: &mut World| {
        entities.items.clear();
        entities.with_sequences(world, |e| e.drop_loot_killed(MobKind::Zombie, origin, 0, false));
        kinds(&entities)
    };
    // The custom type hasn't been published by name. Both clocks and
    // attributes must follow this level's handle even so.
    assert!(drop(&mut level).is_empty() && chest(&mut level).is_empty() && kill(&mut level).is_empty());
    assert!(level.biome_edits.set_block(block, "desert"));
    let diamonds = [Stack::new(Item::DIAMOND, 1)];
    assert_eq!(drop(&mut level), diamonds);
    assert_eq!(chest(&mut level), diamonds);
    assert_eq!(kill(&mut level), [Item::DIAMOND]);
    level.loot_day_time = Some(24_000);
    assert!(drop(&mut level).is_empty() && chest(&mut level).is_empty() && kill(&mut level).is_empty());
    level.loot_day_time = Some(0);
    level.rain_level = 0.5;
    assert!(drop(&mut level).is_empty() && chest(&mut level).is_empty() && kill(&mut level).is_empty());
    level.rain_level = 0.0;
    assert!(level.biome_edits.set_block(block, "plains"));
    assert!(kill(&mut level).is_empty());
    assert!(level.biome_edits.set_block(block, "desert"));

    // A brush rolls once at the suspicious block's centre.
    use voxelcraft::world::archaeology;
    level.load_test_column(glam::IVec2::ZERO, 0);
    for (p, biome, seed) in [(AT, "desert", 42), (AT + IVec3::X, "plains", 0)] {
        level.biome_edits.set_block(p, biome);
        level.set_block(p - IVec3::Y, Block::STONE);
        level.set_block(p, archaeology::SAND);
        assert!(level.set_archaeology_loot(p, archaeology::Table::DesertWell, seed));
        assert!(!level.brush_block(p, IVec3::X));
        assert_eq!(level.loot_sequences.sequences.contains_key("demo:brush"), seed == 0);
        assert!(!level.loot_sequences.sequences.contains_key("minecraft:archaeology/desert_well"));
    }
    assert_eq!(level.emerging_items().collect::<Vec<_>>(), [(AT, diamonds[0], IVec3::X)]);
    let mut restored = make(custom);
    restored.load_archaeology(&level.archaeology_to_string());
    assert_eq!(restored.emerging_items().collect::<Vec<_>>(), [(AT, diamonds[0], IVec3::X)]);
    assert!(restored.buried_table(AT).is_none() && restored.buried_table(AT + IVec3::X).is_none());

    let mut nether = make(Dimension::Nether);
    let mut overworld = world();
    let mut other = Entities::new(3);
    let mut hell = Entities::new(4);
    let mut host = PlayerSession::new(PlayerId::HOST, origin);
    let rules = GameRules::default();
    let mut server = Server::new(
        vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut host }],
        Dimension::Overworld,
        vec![
            LevelRef { dimension: Dimension::Overworld, world: &mut overworld, entities: &mut other },
            LevelRef { dimension: Dimension::Nether, world: &mut nether, entities: &mut hell },
            LevelRef { dimension: custom, world: &mut level, entities: &mut entities },
        ],
        &rules,
        4,
    );
    registry.install();
    server.loot.registries = Some(&loot);
    let mut run = |line| server.run(0, PermissionLevel::Owners, line);
    let nether = run("execute in the_nether if predicate demo:hot");
    let home = run("execute if predicate demo:hot");
    let check = run("execute in demo:ember if predicate demo:local");
    let compute = run("execute in demo:ember run compute default float demo:light");
    let rolled = run("execute in demo:ember run loot give @s loot demo:local");
    Registry::default().install();
    assert_eq!(nether.feedback, ["Test passed"], "{nether:?}");
    assert_eq!(home.errors, ["Test failed"], "{home:?}");
    assert_eq!(check.feedback, ["Test passed"], "{check:?}");
    assert_eq!(compute.feedback, ["demo:light returned value 7.5 (rounded to 7)"], "{compute:?}");
    assert!(rolled.errors.is_empty(), "{rolled:?}");
    assert!(host.inventory.slots.iter().flatten().any(|s| s.item == Item::DIAMOND), "{rolled:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_builtin_chests_children_see_the_commands_clock_player_and_exact_position() {
    use voxelcraft::agent::PermissionLevel;
    use voxelcraft::datapack::game_loot;

    let _held = lock();
    let dir = world_dir("pack-context", "command-child");
    let child = table(&[
        pool(
            Item::DIAMOND,
            r#"{"type":"environment_attribute_check","attribute":"visual/moon_phase","value":"third_quarter"}"#,
        ),
        pool(Item::EMERALD, r#"{"type":"location_check","predicate":{"position":{"x":1.25,"y":129.0,"z":1.75}}}"#),
        pool(
            Item::IRON_INGOT,
            r#"{"type":"entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:player"}}"#,
        ),
    ]);
    pack(
        &dir,
        "children",
        &[
            ("data/minecraft/loot_table/chests/trial_chambers/reward_common.json", &child),
            ("data/minecraft/loot_table/chests/trial_chambers/reward_rare.json", &child),
            ("data/minecraft/loot_table/chests/trial_chambers/reward_unique.json", &child),
        ],
    );
    let _manager = install(&dir);
    let loot = game_loot::registries().unwrap();
    assert!(loot.errors.is_empty(), "{:?}", loot.errors);
    let mut w = world();
    w.loot_day_time = Some(0);
    let mut entities = Entities::new(3);
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(1.25, 129., 1.75));
    let rules = GameRules::default();
    let mut server = Server::new(
        vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut s }],
        Dimension::Overworld,
        vec![LevelRef { dimension: Dimension::Overworld, world: &mut w, entities: &mut entities }],
        &rules,
        4,
    );
    server.loot.registries = Some(&loot);
    server.loot.day_time = Some(54_000);
    let report = server.run(0, PermissionLevel::Owners, "loot give @s loot minecraft:chests/trial_chambers/reward");
    assert!(report.errors.is_empty(), "{report:?}");
    for item in [Item::DIAMOND, Item::EMERALD, Item::IRON_INGOT] {
        assert!(s.inventory.slots.iter().flatten().any(|stack| stack.item == item), "{item:?} {report:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nether_environment_uses_registry_defaults_only_for_missing_positions() {
    use serde_json::json;
    use voxelcraft::datapack::game_loot::WorldEnv;
    use voxelcraft::loot_data::{Condition, Ctx};

    let _held = lock();
    let mut nether = World::new_headless(Arc::new(Generator::new(1).sibling(Dimension::Nether)), empty_sky(), 1);
    let block = IVec3::new(-1, 129, -1);
    let origin = DVec3::new(-0.1, 129.9, -0.9);
    assert!(nether.biome_edits.set_block(block, "crimson_forest"));
    let env = WorldEnv(&nether);
    let mut rng = LootRandom::new(3);
    let mut ctx = Ctx::new(&env, &mut rng);
    let matches = |ctx: &mut Ctx, name: &str, value| {
        Condition::parse(&json!({"type":"environment_attribute_check","attribute":name,"value":value}))
            .unwrap()
            .test(ctx)
    };
    assert!(matches(&mut ctx, "gameplay/fast_lava", json!(true)));
    assert!(matches(&mut ctx, "gameplay/sky_light_level", json!(4)));
    assert!(matches(&mut ctx, "gameplay/water_evaporates", json!(false)));
    assert!(matches(&mut ctx, "visual/fog_end_distance", json!(1024)));
    ctx.origin = Some(origin);
    assert!(matches(&mut ctx, "gameplay/water_evaporates", json!(true)));
    assert!(matches(&mut ctx, "visual/fog_end_distance", json!(96)));
    assert!(matches(
        &mut ctx,
        "gameplay/bed_rule",
        json!({"can_set_spawn":"never","can_sleep":"never","destroy_on_use":true})
    ));
    assert!(matches(&mut ctx, "visual/default_dripstone_particle", json!({"type":"dripping_dripstone_lava"})));
    assert!(!matches(&mut ctx, "visual/default_dripstone_particle", json!({"type":"dripping_dripstone_water"})));
    assert!(matches(
        &mut ctx,
        "visual/ambient_particles",
        json!([{"particle":{"type":"crimson_spore"},"probability":0.025}])
    ));
    assert!(!matches(&mut ctx, "visual/ambient_particles", json!([])));
    assert!(matches(
        &mut ctx,
        "audio/background_music",
        json!({"default":{"sound":"minecraft:music.nether.crimson_forest","min_delay":12000,"max_delay":24000}})
    ));
    assert!(!matches(&mut ctx, "audio/background_music", json!({})));
    assert!(matches(
        &mut ctx,
        "audio/ambient_sounds",
        json!({"loop":"ambient.crimson_forest.loop",
          "mood":{"sound":"ambient.crimson_forest.mood","tick_delay":6000,"block_search_extent":8,"offset":2},
          "additions":{"sound":"ambient.crimson_forest.additions","tick_chance":0.0111}})
    ));
    assert!(!matches(&mut ctx, "audio/ambient_sounds", json!({})));
}

/// A pack's table names built-in tables (`loot_table` entries, by id and
/// inline), which a pack's own file of that id replaces in turn.
#[test]
fn pack_tables_reference_the_built_in_tables() {
    let _held = lock();
    let dir = world_dir("pack-context", "refs");
    let nested = r#"{"type":"minecraft:entity","pools":[
                {"rolls":1,"entries":[{"type":"minecraft:loot_table","value":"minecraft:blocks/diamond_ore"}]},
                {"rolls":1,"entries":[{"type":"minecraft:loot_table","value":{"pools":[{"rolls":1,
                  "entries":[{"type":"minecraft:loot_table","value":"minecraft:entities/cow"}]}]}}]}]}"#;
    let path = "data/minecraft/loot_table/entities/zombie.json";
    pack(&dir, "refs", &[(path, nested)]);
    let zombie = || {
        let mut e = Entities::new(3);
        e.drop_loot_killed(MobKind::Zombie, DVec3::ZERO, 0, false);
        kinds(&e)
    };
    // A pack's own `blocks/diamond_ore` is what a reference rolls.
    pack(&dir, "ore", &[("data/minecraft/loot_table/blocks/diamond_ore.json", &table(&[pool(Item::EMERALD, "")]))]);
    let mut manager = install(&dir);
    let got = zombie();
    assert!(got.contains(&Item::EMERALD) && !got.contains(&Item::DIAMOND), "{got:?}");

    // Removing the override reveals apply_bonus in the built-in diamond
    // ore table. Its TOOL is unavailable in the declared ENTITY context,
    // even in a nested table. Keep the previous working selection.
    assert!(manager.reload_with(&["vanilla", "file/refs"]).is_err());
    assert_eq!(zombie(), got);
    // A generic table admits both tool and attacker. Rolling with no
    // tool yields one diamond, and the nested cow still supplies beef.
    pack(&dir, "refs", &[(path, &nested.replace("minecraft:entity\"", "minecraft:generic\""))]);
    manager.reload_with(&["vanilla", "file/refs"]).unwrap();
    let got = zombie();
    assert!(got.contains(&Item::DIAMOND), "{got:?}");
    assert!(got.contains(&Item::RAW_BEEF), "{got:?}");
    assert!(!got.contains(&Item::ROTTEN_FLESH), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The gameplay tables a pack couldn't change before: shearing a sheep
/// (`shearing/sheep`, its colour as `sheep/color`, the shears as the tool)
/// and picking sweet berries (`harvest/sweet_berry_bush`). The built-in
/// rolls stand without the pack.
#[test]
fn pack_gameplay_tables_replace_shearing_and_harvests() {
    let _held = lock();
    let shears = Stack::new(Item::SHEARS, 1);
    let shear = |color: DyeColor| {
        let mut e = Entities::new(9);
        e.spawn(MobKind::Sheep, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].wool_color = color;
        assert_eq!(e.use_on_sheep_with(0, shears), Some(true));
        assert!(e.mobs[0].sheared);
        e
    };
    let berries = |w: &mut World| {
        w.drops.clear();
        w.set_block(AT, Block(2061));
        assert!(w.harvest_by(AT, None));
        w.drops.iter().map(|(_, s)| s.item).collect::<Vec<_>>()
    };
    let mut w = world();
    // Built in.
    let white = Item::from(Block::wool(DyeColor::White));
    assert!(items(&shear(DyeColor::White)).iter().all(|&(i, _)| i == white));
    assert!(berries(&mut w).iter().all(|&i| i == Item::SWEET_BERRIES));

    let dir = world_dir("pack-context", "gameplay");
    let color = r#"{"type":"minecraft:entity_properties","entity":"this",
        "predicate":{"components":{"minecraft:sheep/color":"white"}}}"#;
    let tool = r#"{"type":"minecraft:match_tool","predicate":{"items":"minecraft:shears"}}"#;
    pack(
        &dir,
        "gameplay",
        &[
            (
                "data/minecraft/loot_table/shearing/sheep.json",
                &table(&[pool(Item::DIAMOND, color), pool(Item::EMERALD, tool)]),
            ),
            (
                "data/minecraft/loot_table/harvest/sweet_berry_bush.json",
                &table(&[pool(Item::GOLD_INGOT, r#"{"type":"minecraft:survives_explosion"}"#)]),
            ),
        ],
    );
    let mut manager = install(&dir);
    // Each item drops on its own, as `Sheep.shear` drops them.
    assert_eq!(items(&shear(DyeColor::White)), [(Item::DIAMOND, 1), (Item::EMERALD, 1)]);
    assert_eq!(items(&shear(DyeColor::Red)), [(Item::EMERALD, 1)]);
    assert_eq!(berries(&mut w), [Item::GOLD_INGOT]);
    // Tables no pack names keep their built-in rolls.
    let mut e = Entities::new(9);
    e.spawn(MobKind::SnowGolem, DVec3::new(0.5, 10.0, 0.5));
    assert!(e.shear_snow_golem_with(0, shears));
    assert_eq!(kinds(&e), [Item::from(Block::CARVED_PUMPKIN)]);

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(items(&shear(DyeColor::White)).iter().all(|&(i, _)| i == white));
    assert!(berries(&mut w).iter().all(|&i| i == Item::SWEET_BERRIES));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pack's creeper table sees a skeleton killer (`#skeletons` as the
/// attacker, the skeleton as the direct entity of its own hit), and a
/// zombie table sees the player's weapon with its enchantments and the
/// effects of the player view the game hands the entities.
#[test]
fn pack_mob_tables_see_the_killer_its_weapon_and_effects() {
    let _held = lock();
    let dir = world_dir("pack-context", "killer");
    let skeletons = r##"{"type":"minecraft:entity_properties","entity":"attacker",
        "predicate":{"minecraft:entity_type":"#minecraft:skeletons"}}"##;
    let direct = r#"{"type":"minecraft:entity_properties","entity":"direct_attacker",
        "predicate":{"minecraft:entity_type":"minecraft:skeleton"}}"#;
    let by_player = r#"{"type":"minecraft:killed_by_player"}"#;
    let sword = r#"{"type":"minecraft:entity_properties","entity":"attacking_player",
        "predicate":{"equipment":{"mainhand":{"items":"minecraft:diamond_sword",
          "predicates":{"minecraft:enchantments":[{"enchantments":"minecraft:sharpness","levels":5}]}}}}}"#;
    let lucky = r#"{"type":"minecraft:entity_properties","entity":"attacking_player",
        "predicate":{"effects":{"minecraft:luck":{}}}}"#;
    pack(
        &dir,
        "killer",
        &[
            (
                "data/minecraft/loot_table/entities/creeper.json",
                &table(&[
                    pool(Item::EMERALD, skeletons),
                    pool(Item::DIAMOND, direct),
                    pool(Item::GOLD_INGOT, by_player),
                ]),
            ),
            (
                "data/minecraft/loot_table/entities/zombie.json",
                &table(&[pool(Item::EMERALD, sword), pool(Item::DIAMOND, lucky)]),
            ),
        ],
    );
    install(&dir);
    for (killer, want) in [
        (MobKind::Skeleton, vec![Item::DIAMOND, Item::EMERALD]),
        (MobKind::Stray, vec![Item::EMERALD]),
        (MobKind::Zombie, vec![]),
    ] {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Creeper, DVec3::new(0.5, 10., 0.5));
        e.spawn(killer, DVec3::new(2.5, 10., 0.5));
        e.ensure_mob_ids();
        let (target, attacker) = (e.mobs[0].uid, e.mobs[1].uid);
        let mut events =
            vec![EntityEvent::MobHit { target, attacker, damage: 100., knockback: DVec3::ZERO, melee: true }];
        e.resolve_mob_hits(&mut events);
        assert!(!e.mobs[0].alive());
        let mut want = want;
        want.sort_by_key(|i| i.0);
        assert_eq!(kinds(&e), want, "{killer:?}");
    }

    let mut blade = Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1);
    blade.enchants.set(Enchantment::Sharpness, 5);
    let player = PlayerId(4);
    let kill = |e: &mut Entities, held: Stack| {
        e.items.clear();
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10., 0.5));
        let i = e.mobs.len() - 1;
        assert_eq!(e.melee_for(i, DVec3::X, Some(held), 100.0, false, None, player), Some(MobKind::Zombie));
        kinds(e)
    };
    let mut e = Entities::new(5);
    // The hit's own weapon, with no view of the player.
    assert_eq!(kill(&mut e, blade), [Item::EMERALD]);
    assert_eq!(kill(&mut e, Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1)), []);
    // The view the game gives: its effects.
    let mut view = EntityView { kind: "minecraft:player".into(), ..Default::default() };
    view.equipment[0] = Some(blade);
    view.effects.push(EffectView {
        id: "minecraft:luck".into(),
        amplifier: 0,
        duration: 600,
        ambient: false,
        visible: true,
    });
    e.set_loot_players(vec![(player, view)]);
    let mut want = vec![Item::DIAMOND, Item::EMERALD];
    want.sort_by_key(|i| i.0);
    assert_eq!(kill(&mut e, blade), want);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Java 26.4.1 ThrownTrident.onHitEntity uses the trident as the direct
/// attacker, including when it has no owner. It does not ignite the victim.
#[test]
fn pack_loot_sees_the_tridents_fire_at_impact_after_a_reload() {
    use voxelcraft::entity::{Ctx, Target, trident::Throw};
    let _held = lock();
    let dir = world_dir("pack-context", "trident");
    let lit = r#"{"type":"minecraft:entity_properties","entity":"direct_attacker",
        "predicate":{"minecraft:entity_type":"minecraft:trident","minecraft:flags":{"is_on_fire":true}}}"#;
    let cold = lit.replace("true", "false");
    let victim = r#"{"type":"minecraft:entity_properties","entity":"this",
        "predicate":{"minecraft:flags":{"is_on_fire":true}}}"#;
    let ownerless = r#"{"type":"minecraft:damage_source_properties","predicate":{"is_direct":true,
        "source_entity":{"minecraft:entity_type":"minecraft:trident"}}}"#;
    pack(
        &dir,
        "trident",
        &[(
            "data/minecraft/loot_table/entities/cow.json",
            &table(&[
                pool(Item::DIAMOND, lit),
                pool(Item::EMERALD, &cold),
                pool(Item::GOLD_INGOT, victim),
                pool(Item::IRON_INGOT, ownerless),
            ]),
        )],
    );
    install(&dir);
    let mut w = world();
    let eye = AT.as_dvec3() + DVec3::splat(0.5);
    let ctx = Ctx {
        players: vec![Target::new(PlayerId::HOST, eye - DVec3::Y, true)],
        daylight: 1.0,
        spawn_light: voxelcraft::simulation::lighting::SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    };
    for (before_save, at_hit, owned, want) in [
        (Block::LAVA, Block::AIR, true, Item::DIAMOND),
        (Block::LAVA, Block::AIR, false, Item::DIAMOND),
        (Block::AIR, Block::AIR, true, Item::EMERALD),
        (Block::LAVA, Block::WATER, true, Item::EMERALD),
        (Block::AIR, Block::LAVA, true, Item::DIAMOND),
    ] {
        let mut e = Entities::new(3);
        let shot = Throw {
            owner: PlayerId::HOST,
            eye,
            y_rot: -90.0,
            x_rot: 0.0,
            carry: DVec3::ZERO,
            on_ground: true,
            creative: false,
        };
        e.throw_trident(Stack::new(voxelcraft::weapons::TRIDENT, 1), shot);
        w.set_block(AT + IVec3::X, before_save);
        e.update(0.05, &w, &ctx);
        // Drop the owner only once the shot is clear of its thrower.
        if !owned {
            e.tridents[0].owner = None;
        }
        let mut props = Default::default();
        e.save_props(&mut props);
        let mut loaded = Entities::new(4);
        loaded.load_props(&props);
        assert_eq!(loaded.tridents[0].burning(), before_save == Block::LAVA);
        assert_eq!(loaded.tridents[0].owner.is_some(), owned);
        let mut guest = Entities::new(5);
        guest.apply_replica_extras(&loaded.replica_extras(eye, 32.0));
        assert_eq!(guest.tridents[0].burning(), loaded.tridents[0].burning());
        w.set_block(AT + IVec3::X * 4, at_hit);
        loaded.spawn(MobKind::Cow, eye + DVec3::X * 5.0 - DVec3::Y * 0.6);
        loaded.mobs[0].health = 1.0;
        let events = loaded.update(0.05, &w, &ctx);
        assert!(events.iter().any(|e| matches!(e,
            EntityEvent::MobShot { killed: true, burning: false, player_kill, .. } if *player_kill == owned
        )));
        let mut expected = vec![want];
        if !owned {
            expected.push(Item::IRON_INGOT);
            expected.sort_by_key(|i| i.0);
        }
        assert_eq!(kinds(&loaded), expected, "{before_save:?} then {at_hit:?} owned={owned}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const FISHING: &str = "minecraft:gameplay/fishing";

#[test]
fn builtin_fishing_without_overrides_keeps_the_catch_and_sequence() {
    use voxelcraft::agent::PermissionLevel;
    use voxelcraft::entity::{CatchContext, roll_catch};

    let _held = lock();
    let mut w = world();
    let mut entities = Entities::new(3);
    let mut ada = PlayerSession::new(PlayerId::HOST, AT.as_dvec3());
    let rules = GameRules::default();
    let mut server = Server::new(
        vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut ada }],
        Dimension::Overworld,
        vec![LevelRef { dimension: Dimension::Overworld, world: &mut w, entities: &mut entities }],
        &rules,
        4,
    );
    // Java 26.4.1 seeds for fish and each junk entry, including bamboo,
    // damaged gear, the water bottle and the stack of ten ink sacs.
    for (biome, jungle) in [("plains", false), ("jungle", true)] {
        assert!(server.levels[0].world.biome_edits.set_block(AT, biome));
        for seed in [1, 8, 16, 44, 58, 60, 90, 91, 143, 341, 359, 384, 584, 1352] {
            let mut rng = Xoroshiro::sequence(seed, FISHING);
            server.levels[0].world.loot_sequences.sequences.insert(FISHING.into(), rng);
            let expected = roll_catch(&mut rng, 0, CatchContext { open_water: false, jungle });
            let line = "loot replace entity @s hotbar.0 fish minecraft:gameplay/fishing 1 129 1";
            let report = server.run(0, PermissionLevel::Owners, line);
            assert!(report.errors.is_empty(), "{report:?}");
            assert_eq!(server.players[0].session.inventory.slots[0], expected, "{biome} {seed}");
            assert_eq!(server.levels[0].world.loot_sequences.sequences[FISHING], rng, "{biome} {seed}");
        }
    }
}

/// With Java 26.4.1's RandomSequence at seed 74, a player rolls fish
/// (11 of 95), but an open-water hook rolls treasure (12 of 100).
#[test]
fn builtin_fishing_children_distinguish_the_command_tool_from_a_live_hook() {
    use voxelcraft::agent::PermissionLevel;
    use voxelcraft::datapack::game_loot;

    let _held = lock();
    let dir = world_dir("pack-context", "fish-child");
    let fish = r##"{"type":"fishing","random_sequence":"demo:child","pools":[{
        "rolls":1,"condition":{"type":"all_of","terms":[
          {"type":"match_tool","predicate":{"items":"fishing_rod",
            "predicates":{"minecraft:enchantments":[{"enchantments":"luck_of_the_sea","levels":3}]}}},
          {"type":"location_check","predicate":{"position":{"x":1.5,"y":129.5,"z":1.5}}},
          {"type":"entity_properties","entity":"this","predicate":{"minecraft:entity_type":"player"}}
        ]},"entries":[{"type":"item","name":"book",
          "modifier":{"type":"enchant_randomly","options":"#demo:catch"}}]
    }]}"##;
    pack(
        &dir,
        "catch",
        &[
            ("data/minecraft/loot_table/gameplay/fishing/fish.json", fish),
            ("data/minecraft/loot_table/gameplay/fishing/treasure.json", &table(&[pool(Item::DIAMOND, "")])),
            ("data/demo/tags/enchantment/catch.json", r#"{"values":["minecraft:mending"]}"#),
        ],
    );
    install(&dir);
    let loot = game_loot::registries().unwrap();
    assert!(loot.errors.is_empty(), "{:?}", loot.errors);
    let mut w = world();
    let mut entities = Entities::new(3);
    let pos = DVec3::new(8.25, 130., 8.75);
    let initial = Xoroshiro::sequence(74, FISHING);
    let mut hook_rng = initial;
    entities.cast_bobber(PlayerId::HOST, pos, DVec3::X, 0, 0);
    entities.bobbers[0].biting = true;
    assert_eq!(entities.reel(PlayerId::HOST, pos, 0, &w, &mut hook_rng), Some(1));
    assert_eq!(items(&entities), [(Item::DIAMOND, 1)]);

    assert!(w.biome_edits.set_block(AT, "plains"));
    w.loot_sequences.sequences.insert(FISHING.into(), initial);
    let mut ada = PlayerSession::new(PlayerId::HOST, pos);
    let mut rod = Stack::new(Item::FISHING_ROD, 1);
    rod.enchants.set(Enchantment::LuckOfTheSea, 3);
    ada.inventory.offhand = Some(rod);
    let rules = GameRules::default();
    let mut server = Server::new(
        vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut ada }],
        Dimension::Overworld,
        vec![LevelRef { dimension: Dimension::Overworld, world: &mut w, entities: &mut entities }],
        &rules,
        4,
    );
    server.loot.registries = Some(&loot);
    let line = "loot give @s fish minecraft:gameplay/fishing 1 129 1 offhand";
    let report = server.run(0, PermissionLevel::Owners, line);
    assert!(report.errors.is_empty(), "{report:?}");
    let mut book = Stack::new(Item::ENCHANTED_BOOK, 1);
    book.enchants.set(Enchantment::Mending, 1);
    assert_eq!(server.players[0].session.inventory.slots[0], Some(book), "{report:?}");

    // The child's enchantment draw uses the parent sequence. Luck of the
    // Sea on the command tool does not change the next roll (junk).
    let mut expected = initial;
    assert_eq!(expected.next_int(95), 11);
    expected.next_int(1); // Mending is the tag's only entry.
    assert_eq!(server.levels[0].world.loot_sequences.sequences[FISHING], expected);
    let report = server.run(0, PermissionLevel::Owners, line);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(ada.inventory.slots[1], Some(Stack::new(Item::LEATHER, 1)));
    assert_eq!(expected.next_int(95), 7);
    expected.next_int(100); // The unmodified junk table.
    assert_eq!(w.loot_sequences.sequences.len(), 1);
    assert_eq!(w.loot_sequences.sequences[FISHING], expected);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn builtin_fishing_junk_uses_the_command_origin_and_the_reward_players_level() {
    use voxelcraft::agent::PermissionLevel;
    use voxelcraft::datapack::game_loot;

    let _held = lock();
    let dir = world_dir("pack-context", "junk-child");
    let junk = table(&[
        pool(Item::EMERALD, r#"{"type":"location_check","predicate":{"position":{"x":4.25,"y":130,"z":1.75}}}"#),
        pool(Item::DIAMOND, r#"{"type":"location_check","predicate":{"position":{"x":1.25,"y":129,"z":1.75}}}"#),
        pool(
            Item::GOLD_INGOT,
            r#"{"type":"all_of","terms":[
              {"type":"entity_properties","entity":"this","predicate":{"minecraft:type_specific/player":{"level":17}}},
              {"type":"environment_attribute_check","attribute":"gameplay/water_evaporates","value":true},
              {"type":"time_check","clock":"overworld","value":54000}
            ]}"#,
        ),
    ]);
    pack(&dir, "junk", &[("data/minecraft/loot_table/gameplay/fishing/junk.json", &junk)]);
    install(&dir);
    let loot = game_loot::registries().unwrap();
    assert!(loot.errors.is_empty(), "{:?}", loot.errors);
    let mut home = world();
    let mut nether = World::new_headless(Arc::new(home.generator.sibling(Dimension::Nether)), empty_sky(), 1);
    nether.loot_day_time = Some(0);
    // Java 26.4.1's server-wide fishing sequence rolls junk twice.
    let mut expected = Xoroshiro::sequence(57, FISHING);
    home.loot_sequences.sequences.insert(FISHING.into(), expected);
    let mut other = Entities::new(1);
    let mut hell = Entities::new(2);
    let mut ada = PlayerSession::new(PlayerId::HOST, DVec3::ZERO);
    let mut bea = PlayerSession::new(PlayerId(2), DVec3::new(1.25, 129., 1.75));
    bea.vitals.xp.level = 17;
    let rules = GameRules::default();
    let mut server = Server::new(
        vec![
            PlayerRef { name: "Ada".into(), selected: 0, session: &mut ada },
            PlayerRef { name: "Bea".into(), selected: 0, session: &mut bea },
        ],
        Dimension::Overworld,
        vec![
            LevelRef { dimension: Dimension::Overworld, world: &mut home, entities: &mut other },
            LevelRef { dimension: Dimension::Nether, world: &mut nether, entities: &mut hell },
        ],
        &rules,
        4,
    );
    server.player_levels = vec![(Dimension::Overworld, true), (Dimension::Nether, true)];
    server.loot.registries = Some(&loot);
    server.loot.day_time = Some(54_000);
    let line = "execute positioned 4.25 130 1.75 run loot give Ada loot minecraft:gameplay/fishing";
    let report = server.run(1, PermissionLevel::Owners, line);
    assert!(report.errors.is_empty(), "{report:?}");
    server.advancement_rewards(1, &advancement::Rewards { loot: vec![FISHING.into()], ..Default::default() });
    let contents = |inv: &Inventory| inv.slots.iter().flatten().map(|s| s.item).collect::<Vec<_>>();
    assert_eq!(contents(&ada.inventory), [Item::EMERALD, Item::GOLD_INGOT], "{report:?}");
    assert_eq!(contents(&bea.inventory), [Item::DIAMOND, Item::GOLD_INGOT]);
    assert_eq!([expected.next_int(95), expected.next_int(95)], [4, 8]);
    assert_eq!(home.loot_sequences.sequences[FISHING], expected);
    assert!(nether.loot_sequences.sequences.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// `FishingHook.retrieve(rod)`: a pack's fishing table tests the rod the
/// player reels with and the level holding the hook.
#[test]
fn pack_fishing_tables_see_the_players_own_rod() {
    let _held = lock();
    let dir = world_dir("pack-context", "rod");
    let mended = r#"{"type":"minecraft:match_tool","predicate":{"items":"minecraft:fishing_rod",
        "predicates":{"minecraft:enchantments":[{"enchantments":"minecraft:mending"}]}}}"#;
    pack(
        &dir,
        "rod",
        &[(
            "data/minecraft/loot_table/gameplay/fishing.json",
            &table(&[
                pool(Item::DIAMOND, r#"{"type":"minecraft:survives_explosion"}"#),
                pool(Item::EMERALD, mended),
                pool(
                    Item::GOLD_INGOT,
                    r#"{"type":"environment_attribute_check","attribute":"gameplay/water_evaporates","value":true}"#,
                ),
            ]),
        )],
    );
    install(&dir);
    let w = world();
    let mut rod = Stack::new(Item::FISHING_ROD, 1);
    rod.enchants.set(Enchantment::Mending, 1);
    let reel = |level: &World, rod: Option<Stack>| {
        let mut e = Entities::new(5);
        let at = DVec3::new(0.5, 140.0, 0.5);
        e.cast_bobber(PlayerId::HOST, at, DVec3::X, 0, 0);
        e.bobbers[0].biting = true;
        assert_eq!(e.reel_with(PlayerId::HOST, at, 0, level, &mut LootRandom::new(1), rod), Some(1));
        e.items.iter().map(|i| i.stack.item).collect::<Vec<_>>()
    };
    assert_eq!(reel(&w, None), [Item::DIAMOND]);
    assert_eq!(reel(&w, Some(Stack::new(Item::FISHING_ROD, 1))), [Item::DIAMOND]);
    assert_eq!(reel(&w, Some(rod)), [Item::DIAMOND, Item::EMERALD]);
    let nether = World::new_headless(Arc::new(w.generator.sibling(Dimension::Nether)), empty_sky(), 1);
    assert_eq!(reel(&nether, None), [Item::DIAMOND, Item::GOLD_INGOT]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `copy_components`, `copy_custom_data` and `copy_state` in a pack's
/// block table: the chest's custom name, its block entity's `CustomName`
/// as custom data, a hive's honey level and a light's level and water.
/// The custom data and copied block properties survive a save and reload.
#[test]
fn pack_block_tables_copy_from_the_block_entity_and_state() {
    let _held = lock();
    let dir = world_dir("pack-context", "copy");
    pack(
        &dir,
        "copy",
        &[
            (
                "data/minecraft/loot_table/blocks/chest.json",
                r#"{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:chest",
                  "modifier":[
                    {"type":"minecraft:copy_components","source":"block_entity","include":["minecraft:custom_name"]},
                    {"type":"minecraft:copy_custom_data","source":"block_entity",
                     "ops":[{"source":"CustomName","target":"shown","op":"replace"}]}]}]}]}"#,
            ),
            (
                "data/minecraft/loot_table/blocks/beehive.json",
                r#"{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:beehive",
                  "modifier":{"type":"minecraft:copy_state","block":"minecraft:beehive","properties":["honey_level"]}}]}]}"#,
            ),
            (
                "data/minecraft/loot_table/blocks/light.json",
                r#"{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:light",
                  "modifier":{"type":"minecraft:copy_state","block":"minecraft:light","properties":["level","waterlogged"]}}]}]}"#,
            ),
        ],
    );
    install(&dir);
    let mut w = world();
    let named = voxelcraft::agent::item_argument::parse("chest[custom_name=\"Stash\"]").unwrap();
    w.set_block(AT, named.item.block().unwrap());
    w.apply_item_components(AT, &named);
    assert_eq!(w.custom_name(AT), Some("Stash"));
    w.drops.clear();
    let chest = named.item.block().unwrap();
    w.set_block(AT, Block::AIR);
    w.spill_block(AT, chest);
    let dropped: Vec<Stack> = w.drops.iter().map(|(_, s)| *s).collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    let got = dropped[0];
    assert_eq!(got.name, named.name, "copy_components of custom_name");
    let data = got.extra.and_then(|e| e.get().custom_data()).expect("copy_custom_data");
    assert!(data.get("shown").is_some(), "{data:?}");
    // Saved and read back.
    let text = voxelcraft::inventory::stack_to_string(Some(got));
    assert_eq!(voxelcraft::inventory::stack_from_str(&text), Some(Some(got)));
    let mut inv = Inventory::default();
    inv.slots[0] = Some(got);
    assert_eq!(Inventory::deserialize(&inv.serialize()).unwrap().slots[0], Some(got));

    let hive = voxelcraft::world::bees::block(false, voxelcraft::world::block::Facing::North, 3);
    w.drops.clear();
    w.spill_with_item(AT, hive, None);
    let dropped: Vec<Stack> = w.drops.iter().map(|(_, s)| *s).collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(dropped[0].hive.map(|h| h.honey), Some(3));
    // A pack can supply a table for a block with no built-in drops.
    let light = voxelcraft::commands::blocks::with_property(Block::LIGHT, "level", "4").unwrap().with_water(true);
    w.drops.clear();
    w.spill_with_item(AT, light, None);
    let dropped: Vec<Stack> = w.drops.iter().map(|(_, s)| *s).collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(dropped[0].apply_block_state(Block::LIGHT), light);
    inv.slots[0] = Some(dropped[0]);
    assert_eq!(Inventory::deserialize(&inv.serialize()).unwrap().slots[0], Some(dropped[0]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An advancement reward goes to its own player: added with the pickup
/// sound for the players near, or dropped as the player drops items (no
/// pickup delay) for that player alone, which the level file keeps.
#[test]
fn advancement_rewards_reach_their_player_and_only_that_player() {
    let _held = lock();
    let dir = world_dir("pack-context", "rewards");
    pack(
        &dir,
        "rewards",
        &[
            (
                "data/demo/advancement/prize.json",
                r#"{"criteria":{"x":{"trigger":"minecraft:location"}},"rewards":{"loot":["demo:prize"],"function":"demo:thanks"}}"#,
            ),
            (
                "data/demo/loot_table/prize.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#,
            ),
            ("data/demo/function/thanks.mcfunction", "give @s minecraft:emerald 2\n"),
        ],
    );
    let manager = install(&dir);
    let prize = advancement::get(advancement::by_key("demo:prize").unwrap()).rewards.clone();
    let packs = manager.packs().clone();
    let mut functions = Functions::new(FunctionLibrary::from_packs(&packs), Default::default());
    let registries = Registries::from_packs(&packs);
    let mut w = world();
    let mut e = Entities::new(1);
    let feet = DVec3::new(8.5, 150.0, 8.5);
    let mut ada = PlayerSession::new(PlayerId::HOST, feet);
    let mut bea = PlayerSession::new(PlayerId(2), feet + DVec3::X);
    let rules = GameRules::default();
    let mut grant = |ada: &mut PlayerSession, bea: &mut PlayerSession, w: &mut World, e: &mut Entities, listener| {
        let players = vec![
            PlayerRef { name: "Ada".into(), selected: 0, session: ada },
            PlayerRef { name: "Bea".into(), selected: 0, session: bea },
        ];
        let levels = vec![LevelRef { dimension: Dimension::Overworld, world: w, entities: e }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &rules, 7);
        server.player_levels = vec![listener, (Dimension::Overworld, true)];
        server.functions = Some(&mut functions);
        server.loot.registries = Some(&registries);
        server.advancement_rewards(1, &prize);
        std::mem::take(&mut server.outputs)
    };
    let count = |inv: &Inventory, it: Item| -> u32 {
        inv.slots.iter().flatten().filter(|s| s.item == it).map(|s| u32::from(s.count)).sum()
    };
    let outputs = grant(&mut ada, &mut bea, &mut w, &mut e, (Dimension::Overworld, true));
    assert_eq!(count(&bea.inventory, Item::DIAMOND), 3);
    assert_eq!(count(&bea.inventory, Item::EMERALD), 2, "the function ran as Bea");
    assert_eq!(count(&ada.inventory, Item::DIAMOND), 0);
    // `ITEM_PICKUP` at Bea, heard by both (they stand a block apart).
    let heard: Vec<PlayerId> = outputs
        .iter()
        .filter_map(|o| match o {
            Output::Sound(p, s) if s.sound == "entity.item.pickup" => {
                assert_eq!((s.source, s.volume, s.pos), (7, 0.2, bea.player.pos));
                assert!((1.3..=2.7).contains(&s.pitch), "{}", s.pitch);
                Some(*p)
            }
            _ => None,
        })
        .collect();
    assert_eq!(heard, [PlayerId::HOST, PlayerId(2)]);
    // The same coordinates in another level or during travel are out of earshot.
    for listener in [(Dimension::Nether, true), (Dimension::Overworld, false)] {
        let outputs = grant(&mut ada, &mut bea, &mut w, &mut e, listener);
        let heard: Vec<_> = outputs
            .iter()
            .filter_map(|o| match o {
                Output::Sound(p, s) if s.sound == "entity.item.pickup" => Some(*p),
                _ => None,
            })
            .collect();
        assert_eq!(heard, [PlayerId(2)]);
    }

    // A full inventory: dropped for Bea alone, from her eyes, at once.
    for s in &mut bea.inventory.slots {
        *s = Some(Stack::new(Item::from(Block::DIRT), 64));
    }
    grant(&mut ada, &mut bea, &mut w, &mut e, (Dimension::Overworld, true));
    let reward = e.items.iter().find(|i| i.stack.item == Item::DIAMOND).expect("dropped");
    let reward = *reward;
    assert_eq!(reward.stack.count, 3);
    assert_eq!(reward.owner, Some(PlayerId(2)));
    assert_eq!(reward.pickup_delay, 0.0);
    assert!((reward.pos.y - (bea.player.eye().y - 0.3)).abs() < 1e-9);
    // Saved and read back with its owner; an older record has none.
    let text = reward.serialize();
    assert!(text.contains(",own=2"));
    let back = ItemEntity::deserialize(&text, &mut Rng::new(1)).unwrap();
    assert_eq!((back.owner, back.stack), (Some(PlayerId(2)), reward.stack));
    assert!(back.pos.distance(reward.pos) < 1e-3);
    let plain = ItemEntity::new(reward.stack, reward.pos, DVec3::ZERO, 0.0, &mut Rng::new(1));
    assert_eq!(ItemEntity::deserialize(&plain.serialize(), &mut Rng::new(1)).unwrap().owner, None);
    // Only Bea picks it up; it merges only with items of hers.
    let mut ground = Entities::new(1);
    ground.items.push(back);
    ground.items.push(ItemEntity::new(reward.stack, reward.pos, DVec3::ZERO, 0.0, &mut Rng::new(2)));
    voxelcraft::entity::item::merge(&mut ground.items);
    assert_eq!(ground.items.len(), 2, "an owned item keeps to itself");
    let mut theirs = Inventory::default();
    let taken = ground.pick_up_items_by(PlayerId::HOST, reward.pos, &mut theirs);
    assert_eq!(taken.len(), 1, "Ada takes only the unowned one");
    assert_eq!(ground.items.iter().map(|i| i.owner).collect::<Vec<_>>(), [Some(PlayerId(2))]);
    let mut hers = Inventory::default();
    assert_eq!(ground.pick_up_items_by(PlayerId(2), reward.pos, &mut hers).len(), 1);
    assert!(ground.items.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A returning guest earns loot and runs a reward function in their saved
/// level, even when its terrain has the same shape as the Overworld.
#[test]
fn a_lan_guest_on_the_harness_host_gets_its_rewards() {
    let _held = lock();
    let dir = world_dir("pack-context", "lan");
    let in_room = r#"{"type":"minecraft:location_check","predicate":{"dimension":"demo:rooms/studio"}}"#;
    let in_overworld = r#"{"type":"minecraft:location_check","predicate":{"dimension":"overworld"}}"#;
    let prize = table(&[pool(Item::DIAMOND, in_room), pool(Item::GOLD_INGOT, in_overworld)]);
    pack(
        &dir,
        "rewards",
        &[
            ("data/demo/dimension/rooms/studio.json", r#"{"type":"overworld","generator":{"type":"debug"}}"#),
            (
                "data/demo/advancement/prize.json",
                r#"{"criteria":{"x":{"trigger":"minecraft:location"}},"rewards":{"loot":["demo:prize"],"function":"demo:thanks"}}"#,
            ),
            ("data/demo/loot_table/prize.json", &prize),
            ("data/demo/predicate/in_room.json", in_room),
            ("data/demo/function/thanks.mcfunction", "execute if predicate demo:in_room run give @s emerald 2\n"),
        ],
    );
    let (mut manager, ..) = voxelcraft::datapack::PackManager::open_world(&dir, &Default::default(), &[]).unwrap();
    manager.install();
    std::fs::write(
        dir.join(voxelcraft::lan::headless::PLAYERS_FILE),
        r#"[{"name":"Guest","dimension":"demo:rooms/studio"}]"#,
    )
    .unwrap();
    let mut chunk = ChunkData::Uniform(Block::AIR);
    for z in 0..32 {
        for x in 0..32 {
            chunk.set(x, 22, z, Block::STONE);
        }
    }
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(chunk));
    let world = World::new_headless(Arc::new(Generator::new(12345)), saved, 2);
    let spawn = DVec3::new(0.5, 151.0, 0.5);
    manager.dimensions.install();
    let host = HeadlessHost::new("127.0.0.1:0".parse().unwrap(), world, spawn, GameMode::Survival);
    voxelcraft::world::custom_dimension::Registry::default().install();
    let mut host = host.unwrap().with_saves(dir.clone()).unwrap();
    let mut client = Connection::connect(host.address(), "Guest").unwrap();
    let mut local = Connection::connect(host.address(), "Local").unwrap();
    let id = advancement::by_key("demo:prize").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let count = |inv: &Inventory, it: Item| -> u32 {
        inv.slots.iter().flatten().filter(|s| s.item == it).map(|s| u32::from(s.count)).sum()
    };
    loop {
        host.step().unwrap();
        let _ = client.poll().unwrap();
        let _ = local.poll().unwrap();
        if let Some(guest) = host.players.get("Guest")
            && let Some(local) = host.players.get("Local")
            && guest.session.advancements.is_done(id)
            && local.session.advancements.is_done(id)
        {
            assert_eq!(host.dimension_of("Guest").id(), "demo:rooms/studio");
            assert_eq!(count(&guest.session.inventory, Item::DIAMOND), 1);
            assert_eq!(count(&guest.session.inventory, Item::EMERALD), 2);
            assert_eq!(count(&guest.session.inventory, Item::GOLD_INGOT), 0);
            assert_eq!(count(&local.session.inventory, Item::GOLD_INGOT), 1);
            assert_eq!(count(&local.session.inventory, Item::DIAMOND), 0);
            assert_eq!(count(&local.session.inventory, Item::EMERALD), 0);
            break;
        }
        assert!(Instant::now() < deadline, "the guest never got its reward");
        std::thread::sleep(Duration::from_millis(1));
    }
    // A reload after the session tick can give the old index to an unrelated advancement.
    host.players.get_mut("Guest").unwrap().session.advancements.defer(id);
    pack(&dir, "other", &[("data/demo/advancement/first.json", r#"{"criteria":{"x":{"trigger":"impossible"}}}"#)]);
    manager.reload_with(&["vanilla", "file/rewards", "file/other"]).unwrap();
    let new_id = advancement::by_key("demo:prize").unwrap();
    assert_ne!(id, new_id);
    host.give_advancement_rewards();
    assert_eq!(count(&host.players["Guest"].session.inventory, Item::EMERALD), 4);
    host.players.get_mut("Guest").unwrap().session.advancements.defer(new_id);
    manager.reload_with(&["vanilla"]).unwrap();
    host.give_advancement_rewards();
    assert_eq!(count(&host.players["Guest"].session.inventory, Item::EMERALD), 4);
    client.close("Player left");
    local.close("Player left");
    drop(host);
    let _ = std::fs::remove_dir_all(&dir);
}
