//! Pack loot at the point of a death or a fishing hook, between host ticks.
mod common;

use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::survival_items::{ItemUse, use_rod};
use voxelcraft::world::World;
use voxelcraft::world::terrain::{Dimension, Generator};

const AT: IVec3 = IVec3::new(1, 65, 1);

fn install_table(path: &str, table: &str) -> common::Installed {
    let held = common::lock();
    let dir = common::world_dir("biome-loot", "pack");
    common::pack(&dir, "test", &[(path, table)]);
    common::install(&dir);
    std::fs::remove_dir_all(dir).unwrap();
    held
}

fn drops(entities: &mut Entities) -> Vec<Item> {
    entities.items.clear();
    // Deliberately give the death no World or fresh sequence loan.
    entities.drop_loot_killed(MobKind::Zombie, AT.as_dvec3() + 0.5, 0, false);
    entities.items.iter().map(|i| i.stack.item).collect()
}

#[test]
fn fillbiome_updates_entity_loot_in_the_target_level_before_the_next_tick() {
    let _held = install_table(
        "data/minecraft/loot_table/entities/zombie.json",
        r#"{"type":"minecraft:entity","pools":[
            {"rolls":1,"condition":{"type":"location_check","predicate":{"biomes":"minecraft:plains"}},
             "entries":[{"type":"item","name":"minecraft:emerald"}]},
            {"rolls":1,"condition":{"type":"location_check","predicate":{"biomes":"minecraft:desert"}},
             "entries":[{"type":"item","name":"minecraft:diamond"}]}
        ]}"#,
    );
    let root = Arc::new(Generator::new(1));
    let mut nether = World::new_headless(Arc::new(root.sibling(Dimension::Nether)), Default::default(), 1);
    let mut home = World::new_headless(root, Default::default(), 1);
    nether.load_test_column(IVec2::ZERO, 0);
    let mut home_entities = Entities::new(1);
    let mut nether_entities = Entities::new(2);
    let mut host = PlayerSession::new(PlayerId::HOST, AT.as_dvec3());
    let rules = GameRules::default();
    let mut server = Server::new(
        vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut host }],
        Dimension::Overworld,
        vec![
            LevelRef { dimension: Dimension::Overworld, world: &mut home, entities: &mut home_entities },
            LevelRef { dimension: Dimension::Nether, world: &mut nether, entities: &mut nether_entities },
        ],
        &rules,
        1,
    );
    for level in &mut server.levels {
        assert!(level.world.biome_edits.set_block(AT, "plains"));
        level.entities.set_loot_level(level.world);
        assert_eq!(drops(level.entities), [Item::EMERALD]);
    }
    for (tail, changed, item) in [
        ("desert", true, Item::DIAMOND),
        ("plains replace forest", false, Item::DIAMOND),
        ("plains replace desert", true, Item::EMERALD),
        ("desert replace #minecraft:is_overworld", true, Item::DIAMOND),
    ] {
        let line = format!("execute in the_nether run fillbiome 1 65 1 1 65 1 {tail}");
        let reply = server.run(0, PermissionLevel::Owners, &line);
        if changed {
            assert!(reply.errors.is_empty(), "{line}: {reply:?}");
        } else {
            assert_eq!(reply.errors, ["No biome entries were changed"], "{line}");
        }
        assert_eq!(drops(server.levels[1].entities), [item], "{line}");
        assert_eq!(drops(server.levels[0].entities), [Item::EMERALD], "{line}");
    }
}

#[test]
fn fishing_uses_the_live_hook_biome_clock_and_weather_at_retrieval() {
    let _held = install_table(
        "data/minecraft/loot_table/gameplay/fishing.json",
        r#"{"type":"minecraft:fishing","pools":[
            {"rolls":1,"condition":{"type":"environment_attribute_check","attribute":"gameplay/snow_golem_melts","value":true},
             "entries":[{"type":"item","name":"minecraft:diamond"}]},
            {"rolls":1,"condition":{"type":"environment_attribute_check","attribute":"visual/moon_phase","value":"third_quarter"},
             "entries":[{"type":"item","name":"minecraft:emerald"}]},
            {"rolls":1,"condition":{"type":"environment_attribute_check","attribute":"gameplay/bees_stay_in_hive","value":true},
             "entries":[{"type":"item","name":"minecraft:gold_ingot"}]}
        ]}"#,
    );
    let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 1);
    let hook = AT.as_dvec3() + 0.5;
    let mut angler = PlayerSession::new(PlayerId::HOST, hook + DVec3::X * 5.0);
    angler.inventory.slots[0] = Some(Stack::new(Item::FISHING_ROD, 1));
    assert!(world.biome_edits.set_block(angler.player.pos.floor().as_ivec3(), "plains"));
    assert!(world.biome_edits.set_block(AT, "plains"));
    world.loot_day_time = Some(6000);
    let mut entities = Entities::new(1);
    entities.set_loot_level(&world);
    let mut fish = |world: &mut World| {
        entities.items.clear();
        let mut rod = |entities: &mut Entities| {
            let hand = ItemUse {
                player: &angler.player,
                inventory: &mut angler.inventory,
                slot: 0,
                creative: false,
                owner: angler.id,
                spare_block: false,
            };
            assert_eq!(use_rod(hand, world, entities, 0), Some(false));
        };
        rod(&mut entities);
        entities.bobbers[0].pos = hook;
        entities.bobbers[0].biting = true;
        rod(&mut entities);
        entities.items.iter().map(|i| i.stack.item).collect::<Vec<_>>()
    };
    assert!(fish(&mut world).is_empty());
    // Keep the old entity snapshot to distinguish a live roll from the fallback.
    assert!(world.biome_edits.set_block(AT, "desert"));
    assert_eq!(fish(&mut world), [Item::DIAMOND]);
    world.loot_day_time = Some(2 * 24_000 + 6000);
    assert_eq!(fish(&mut world), [Item::DIAMOND, Item::EMERALD]);
    world.rain_level = 0.5;
    assert_eq!(fish(&mut world), [Item::DIAMOND, Item::EMERALD, Item::GOLD_INGOT]);
    assert_eq!(angler.inventory.slots[0].unwrap().damage, 4);
}
