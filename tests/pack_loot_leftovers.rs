//! v1.10 Track 7: the pack and loot leftovers (DEF-05, BLD-05a): block
//! and item tags Java 26.4's code reads that a data pack now changes
//! (fence and wall joins, gliding through vines, falls, ice melting,
//! enchantability, repair materials), a container's `LootTable` rolled
//! from a pack's table when first reached, and Java's loot validation of
//! a pack's tables. See
//! `docs/verification/2026-12-10-v1.10-track-7-packs-loot.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use glam::IVec3;
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::enchant::{self, ItemSet};
use voxelcraft::inventory::extra::ContainerLoot;
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::Generator;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Holds the lock; puts the built-in data back when dropped.
struct Installed(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Installed {
    fn drop(&mut self) {
        datapack::active::reset();
    }
}

fn lock() -> Installed {
    Installed(ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()))
}

const MCMETA: &str = r#"{"pack":{"description":"Test pack","min_format":129,"max_format":129}}"#;

fn world_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-pack-leftovers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("datapacks")).unwrap();
    dir
}

fn pack(world: &Path, name: &str, files: &[(&str, &str)]) {
    let root = world.join("datapacks").join(name);
    let mut all = vec![("pack.mcmeta", MCMETA)];
    all.extend_from_slice(files);
    for (path, text) in all {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn world() -> World {
    let mut saved = rustc_hash::FxHashMap::default();
    for y in 0..8 {
        saved.insert(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    }
    let mut w = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

const AT: IVec3 = IVec3::new(1, 129, 1);

#[test]
fn pack_block_tags_join_fences_and_walls_and_change_vines_and_ice() {
    let _held = lock();
    use voxelcraft::world::shape::{fence_connects, pane_connects_on, wall_connects};
    let east = Facing::East;
    assert!(!fence_connects(Block::OAK_FENCE, Block::NETHER_BRICK_FENCE, east), "wooden and nether brick apart");
    assert!(!wall_connects(Block::OAK_FENCE, east));
    assert!(voxelcraft::world::overworld_blocks::VINE.can_glide_through());
    assert!(!Block::LADDER.can_glide_through());
    assert!(!Block::STONE.pack_resets_fall());
    assert!(!voxelcraft::content::mining::ice_support(Block::POPPY));

    let dir = world_dir("blocks");
    pack(
        &dir,
        "blocks",
        &[
            ("data/minecraft/tags/block/wooden_fences.json", r#"{"values":["minecraft:nether_brick_fence"]}"#),
            ("data/minecraft/tags/block/walls.json", r#"{"values":["minecraft:oak_fence"]}"#),
            ("data/minecraft/tags/block/can_glide_through.json", r#"{"replace":true,"values":["minecraft:ladder"]}"#),
            ("data/minecraft/tags/block/fall_damage_resetting.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/ice_melts_when_destroyed_above.json", r#"{"values":["minecraft:poppy"]}"#),
        ],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    // `FenceBlock.isSameFence`: both in `#fences`, both wooden now.
    assert!(fence_connects(Block::OAK_FENCE, Block::NETHER_BRICK_FENCE, east));
    // `WallBlock.connectsTo` and `IronBarsBlock.attachsTo` read `#walls`.
    assert!(wall_connects(Block::OAK_FENCE, east));
    assert!(pane_connects_on(Block::OAK_FENCE, east));
    // `LivingEntity.onClimbable`: a glider passes through the tag's blocks.
    assert!(Block::LADDER.can_glide_through());
    assert!(!voxelcraft::world::overworld_blocks::VINE.can_glide_through());
    assert!(Block::STONE.pack_resets_fall());
    // `IceBlock.playerDestroy`: the block below melts the ice into water.
    assert!(voxelcraft::content::mining::ice_support(Block::POPPY));

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(!fence_connects(Block::OAK_FENCE, Block::NETHER_BRICK_FENCE, east));
    assert!(!wall_connects(Block::OAK_FENCE, east));
    assert!(voxelcraft::world::overworld_blocks::VINE.can_glide_through());
    assert!(!Block::STONE.pack_resets_fall());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_item_tags_change_enchantability_and_repair_materials() {
    let _held = lock();
    let iron_pick = Item::tool(ToolKind::Pickaxe, Tier::Iron);
    assert!(!ItemSet::Sweeping.contains(Item::STICK));
    assert!(ItemSet::Mining.contains(iron_pick));
    assert!(enchant::repairs(iron_pick, Item::IRON_INGOT));
    assert!(!enchant::repairs(iron_pick, Item::STICK));

    let dir = world_dir("items");
    pack(
        &dir,
        "items",
        &[
            ("data/minecraft/tags/item/enchantable/sweeping.json", r#"{"values":["minecraft:stick"]}"#),
            ("data/minecraft/tags/item/enchantable/mining.json", r#"{"replace":true,"values":["minecraft:shears"]}"#),
            ("data/minecraft/tags/item/iron_tool_materials.json", r#"{"replace":true,"values":["minecraft:stick"]}"#),
        ],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert!(ItemSet::Sweeping.contains(Item::STICK));
    assert!(!ItemSet::Mining.contains(iron_pick));
    assert!(ItemSet::Mining.contains(Item::SHEARS));
    // `Item.Properties.repairable(#iron_tool_materials)`.
    assert!(enchant::repairs(iron_pick, Item::STICK));
    assert!(!enchant::repairs(iron_pick, Item::IRON_INGOT));

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(!ItemSet::Sweeping.contains(Item::STICK));
    assert!(enchant::repairs(iron_pick, Item::IRON_INGOT));
    let _ = std::fs::remove_dir_all(&dir);
}

const ONE_DIAMOND: &str = r#"{
  "type": "minecraft:chest",
  "pools": [
    {"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]},
    {"rolls": 1, "condition": {"type": "minecraft:entity_properties", "entity": "this",
      "predicate": {"minecraft:entity_type": "minecraft:player"}},
     "entries": [{"type": "minecraft:item", "name": "minecraft:emerald"}]}
  ]
}"#;

#[test]
fn a_container_rolls_a_pack_table_when_first_reached_with_its_opener() {
    let _held = lock();
    let dir = world_dir("container-loot");
    pack(&dir, "loot", &[("data/test/loot_table/one_diamond.json", ONE_DIAMOND)]);
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert!(manager.packs().validation_problems().is_empty(), "{:?}", manager.packs().validation_problems());

    let loot = ContainerLoot { loot_table: "test:one_diamond".into(), seed: 0 };
    // No player: the emerald's pool needs `THIS_ENTITY` to be a player.
    let mut w = world();
    w.set_block(AT, Block::CHEST);
    w.set_container_loot(AT, Some(loot.clone()));
    w.chest_mut(AT);
    let got: Vec<Item> = w.chest(AT).unwrap().slots.iter().flatten().map(|s| s.item).collect();
    assert_eq!(got, [Item::DIAMOND]);
    // A player opening it: both pools.
    let mut w = world();
    w.set_block(AT, Block::BARREL);
    w.set_container_loot(AT, Some(loot));
    let this = voxelcraft::loot_data::EntityView { kind: "minecraft:player".into(), ..Default::default() };
    let opener = voxelcraft::world::container_loot::Opener { this: &this, luck: 0.0 };
    assert_eq!(w.unpack_container_loot(AT, Some(&opener)).as_deref(), Some("test:one_diamond"));
    let mut got: Vec<Item> = w.chest(AT).unwrap().slots.iter().flatten().map(|s| s.item).collect();
    got.sort_by_key(|i| i.0);
    let mut want = vec![Item::DIAMOND, Item::EMERALD];
    want.sort_by_key(|i| i.0);
    assert_eq!(got, want);
    manager.reload_with(&["vanilla"]).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_table_using_what_its_context_lacks_fails_validation() {
    let _held = lock();
    let dir = world_dir("validation");
    pack(
        &dir,
        "invalid",
        &[(
            "data/test/loot_table/tooled.json",
            r#"{"type":"minecraft:chest","pools":[{"rolls":1,"entries":[{"type":"minecraft:item",
              "name":"minecraft:stone","modifier":{"type":"minecraft:apply_bonus",
              "enchantment":"minecraft:fortune","formula":"minecraft:ore_drops"}}]}]}"#,
        )],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    let problems = manager.packs().validation_problems();
    assert_eq!(
        problems,
        ["loot data at {test:tooled@minecraft:loot_table}.pools[0].entries[0].modifier: [Error] Parameters \
          [<parameter minecraft:tool>] are not provided in this context"]
    );
    manager.reload_with(&["vanilla"]).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
