//! v1.7 Track 2: data packs change the game's own drops and the tags
//! blocks and mobs behave by (DEF-05, the data half): a pack's block, mob,
//! fishing and gift tables replace the built-in rolls wherever the game
//! rolls them, and a pack's mining, fire and mob tags take effect, until a
//! reload takes the pack away. See
//! `docs/verification/2026-12-07-v1.7-track-2-loot-tags.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use glam::{DVec3, IVec3};
use voxelcraft::datapack::game_tags::{self, EntityTag};
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::enchant::Creature;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::mining;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::loot::LootRandom;
use voxelcraft::world::terrain::{Dimension, Generator};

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

const MCMETA: &str = r#"{"pack":{"description":"Test pack","min_format":121,"max_format":121}}"#;

fn world_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-pack-loot-{name}-{}", std::process::id()));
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
    saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    World::new_headless(Arc::new(Generator::new(1)), saved, 2)
}

const AT: IVec3 = IVec3::new(1, 129, 1);

/// What breaking `block` with `held` drops.
fn mined(w: &mut World, block: Block, held: Option<Item>) -> Vec<(Item, u8)> {
    w.drops.clear();
    w.spill_with_item(AT, block, held.map(|i| Stack::new(i, 1)));
    w.drops.drain(..).map(|(_, s)| (s.item, s.count)).collect()
}

/// What a zombie killed at the origin drops (its table's part; equipment
/// and experience are separate).
fn zombie_drops(looting: u8, player_kill: bool) -> Vec<(Item, u8)> {
    let mut e = Entities::new(3);
    e.drop_loot_killed(MobKind::Zombie, DVec3::ZERO, looting, player_kill);
    e.items.iter().map(|i| (i.stack.item, i.stack.count)).collect()
}

const DIRT_TABLE: &str = r#"{"type":"minecraft:block","pools":[
    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]},
    {"rolls":1,"condition":{"type":"minecraft:match_tool","predicate":{"items":"minecraft:diamond_shovel"}},
     "entries":[{"type":"minecraft:item","name":"minecraft:emerald"}]}],
  "random_sequence":"minecraft:blocks/dirt"}"#;

const ZOMBIE_TABLE: &str = r#"{"type":"minecraft:entity","pools":[
    {"rolls":1,"condition":{"type":"minecraft:killed_by_player"},
     "entries":[{"type":"minecraft:item","name":"minecraft:emerald","modifier":{"type":"minecraft:set_count","count":2}}]},
    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stick",
     "modifier":{"type":"minecraft:enchanted_count_increase","count":1,"enchantment":"minecraft:looting"}}]}]}"#;

#[test]
fn pack_block_and_mob_tables_replace_the_built_in_drops_until_reload() {
    let _held = lock();
    let dir = world_dir("drops");
    pack(
        &dir,
        "loot",
        &[
            ("data/minecraft/loot_table/blocks/dirt.json", DIRT_TABLE),
            ("data/minecraft/loot_table/entities/zombie.json", ZOMBIE_TABLE),
            // A broken file for a built-in table: nothing drops.
            ("data/minecraft/loot_table/blocks/gravel.json", "{ not json"),
        ],
    );
    let shovel = Item::tool(ToolKind::Shovel, Tier::Diamond);
    let mut w = world();
    // The built-in drops first.
    assert_eq!(mined(&mut w, Block::DIRT, None), [(Item::from(Block::DIRT), 1)]);
    assert!(zombie_drops(0, true).iter().all(|&(i, _)| i != Item::EMERALD && i != Item::STICK));
    let before_stone = mined(&mut w, Block::STONE, Some(Item::tool(ToolKind::Pickaxe, Tier::Wood)));

    let manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    assert_eq!(manager.repository.selected_ids(), ["vanilla", "file/loot"]);
    manager.install();
    assert_eq!(mined(&mut w, Block::DIRT, None), [(Item::DIAMOND, 1)]);
    // `match_tool` sees the tool that broke it.
    assert_eq!(mined(&mut w, Block::DIRT, Some(shovel)), [(Item::DIAMOND, 1), (Item::EMERALD, 1)]);
    assert_eq!(mined(&mut w, Block::GRAVEL, None), []);
    // Tables no pack names keep their built-in drops.
    assert_eq!(mined(&mut w, Block::STONE, Some(Item::tool(ToolKind::Pickaxe, Tier::Wood))), before_stone);
    // A mob's: `killed_by_player`, and the killer's Looting.
    assert_eq!(zombie_drops(0, true), [(Item::EMERALD, 2), (Item::STICK, 1)]);
    assert_eq!(zombie_drops(3, true), [(Item::EMERALD, 2), (Item::STICK, 4)]);
    assert_eq!(zombie_drops(0, false), [(Item::STICK, 1)]);

    // The world's saved pack list opens the same packs again.
    let saved = DataPackConfig::deserialize(&manager.config().serialize());
    datapack::active::reset();
    assert_eq!(mined(&mut w, Block::DIRT, None), [(Item::from(Block::DIRT), 1)]);
    let mut reopened = PackManager::open(Some(&dir), &saved);
    reopened.install();
    assert_eq!(mined(&mut w, Block::DIRT, None), [(Item::DIAMOND, 1)]);

    // `/reload` without the pack: the built-in drops again.
    reopened.reload_with(&["vanilla"]);
    assert_eq!(mined(&mut w, Block::DIRT, None), [(Item::from(Block::DIRT), 1)]);
    assert!(!mined(&mut w, Block::GRAVEL, None).is_empty());
    assert!(zombie_drops(0, true).iter().all(|&(i, _)| i != Item::EMERALD && i != Item::STICK));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_tables_reach_explosions_fishing_and_gifts() {
    let _held = lock();
    let dir = world_dir("rolls");
    pack(
        &dir,
        "rolls",
        &[
            // Only blocks surviving the blast drop (Java's `survives_explosion`).
            (
                "data/minecraft/loot_table/blocks/sand.json",
                r#"{"pools":[{"rolls":1,"condition":{"type":"minecraft:survives_explosion"},
                    "entries":[{"type":"minecraft:item","name":"minecraft:gold_ingot"}]}]}"#,
            ),
            (
                "data/minecraft/loot_table/gameplay/fishing.json",
                r#"{"type":"minecraft:fishing","pools":[
                    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]},
                    {"rolls":1,"condition":{"type":"minecraft:entity_properties","entity":"this",
                      "predicate":{"minecraft:type_specific/fishing_hook":{"in_open_water":true}}},
                     "entries":[{"type":"minecraft:item","name":"minecraft:emerald"}]}]}"#,
            ),
            (
                "data/minecraft/loot_table/gameplay/piglin_bartering.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:netherite_ingot"}]}]}"#,
            ),
        ],
    );
    let manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    let mut w = world();
    // A blast of radius 1 keeps every drop; of a huge radius, almost none.
    w.drops.clear();
    w.spill_exploded(AT, Block::SAND, Some(1.0));
    assert_eq!(w.drops.iter().map(|(_, s)| s.item).collect::<Vec<_>>(), [Item::GOLD_INGOT]);
    w.drops.clear();
    for _ in 0..50 {
        w.spill_exploded(AT, Block::SAND, Some(1.0e6));
    }
    assert!(w.drops.len() < 5, "{} of 50 survived", w.drops.len());

    // A reel with a bite rolls the pack's fishing table; a new hook is in
    // open water (`FishingHook.openWater` starts true).
    let mut e = Entities::new(5);
    e.cast_bobber(PlayerId::HOST, DVec3::new(0.5, 140.0, 0.5), DVec3::X, 0, 0);
    e.bobbers[0].biting = true;
    let wear = e.reel(PlayerId::HOST, DVec3::new(0.5, 140.0, 0.5), 0, &w, &mut LootRandom::new(1));
    assert_eq!(wear, Some(1));
    let caught: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
    assert_eq!(caught, [Item::DIAMOND, Item::EMERALD]);
    // `type_specific/fishing_hook` tests the hook's `in_open_water`.
    let hook = |open: bool| {
        let c = voxelcraft::loot_data::Condition::parse(&serde_json::json!({
            "type": "minecraft:entity_properties", "entity": "this",
            "predicate": {"minecraft:type_specific/fishing_hook": {"in_open_water": true}}
        }))
        .unwrap();
        let view = voxelcraft::loot_data::EntityView { fishing_hook: Some(open), ..Default::default() };
        let mut rng = LootRandom::new(1);
        let env = voxelcraft::loot_data::NoEnv;
        let mut ctx = voxelcraft::loot_data::Ctx::new(&env, &mut rng);
        ctx.this = Some(&view);
        c.test(&mut ctx)
    };
    assert!(hook(true) && !hook(false));

    let a = datapack::active::active().unwrap();
    assert!(a.game_loot.get("minecraft:gameplay/piglin_bartering").is_some());
    datapack::active::reset();
    assert!(datapack::game_loot::lookup("minecraft:gameplay/piglin_bartering").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_tags_change_mining_fire_and_mobs_until_reload() {
    let _held = lock();
    let dir = world_dir("tags");
    pack(
        &dir,
        "tags",
        &[
            // Added to the built-in tags, which keep their own values.
            ("data/minecraft/tags/block/mineable/pickaxe.json", r#"{"values":["minecraft:dirt"]}"#),
            ("data/minecraft/tags/block/needs_diamond_tool.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/infiniburn_overworld.json", r#"{"values":["minecraft:oak_planks"]}"#),
            ("data/minecraft/tags/entity_type/fall_damage_immune.json", r#"{"values":["minecraft:cow"]}"#),
            ("data/minecraft/tags/entity_type/sensitive_to_smite.json", r#"{"values":["minecraft:pig"]}"#),
            // Replaced outright.
            ("data/minecraft/tags/entity_type/skeletons.json", r#"{"replace":true,"values":["minecraft:pillager"]}"#),
        ],
    );
    let wood = Some(Item::tool(ToolKind::Pickaxe, Tier::Wood));
    let iron = Some(Item::tool(ToolKind::Pickaxe, Tier::Iron));
    let diamond = Some(Item::tool(ToolKind::Pickaxe, Tier::Diamond));
    let dirt_by_pickaxe = mining::break_time(Block::DIRT, wood);
    assert!(mining::can_harvest(Block::STONE, iron));
    assert_eq!(game_tags::infiniburn(Block::PLANKS, Dimension::Overworld), None);
    assert_eq!(MobKind::Pig.enchant_target(), Creature::Other);

    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    // `#mineable/pickaxe`: a pickaxe digs dirt at its tier speed now, and
    // still digs stone.
    assert!(mining::break_time(Block::DIRT, wood) < dirt_by_pickaxe);
    assert!(!mining::can_harvest(Block::STONE, wood));
    // `#needs_diamond_tool` feeds `#incorrect_for_iron_tool`.
    assert!(!mining::can_harvest(Block::STONE, iron));
    assert!(mining::can_harvest(Block::STONE, diamond));
    assert!(mining::can_harvest(Block::IRON_ORE, Some(Item::tool(ToolKind::Pickaxe, Tier::Stone))));
    // Fire on planks in the Overworld now burns forever.
    assert_eq!(game_tags::infiniburn(Block::PLANKS, Dimension::Overworld), Some(true));
    assert_eq!(game_tags::infiniburn(Block::NETHERRACK, Dimension::Overworld), Some(true));
    // `#infiniburn_nether` and `#infiniburn_end` hold `#infiniburn_overworld`.
    assert_eq!(game_tags::infiniburn(Block::PLANKS, Dimension::Nether), Some(true));
    assert_eq!(game_tags::infiniburn(Block::BEDROCK, Dimension::End), Some(true));
    assert_eq!(game_tags::infiniburn(Block::BEDROCK, Dimension::Overworld), Some(false));
    // Mobs.
    assert_eq!(game_tags::entity(EntityTag::FallDamageImmune, MobKind::Cow), Some(true));
    // v1.8 Track 2: the tables hold only what the packs changed; the
    // chicken is in the built-in tag, so the game's own table answers.
    assert_eq!(game_tags::entity(EntityTag::FallDamageImmune, MobKind::Chicken), None);
    assert_eq!(MobKind::Pig.enchant_target(), Creature::Undead);
    assert_eq!(MobKind::Zombie.enchant_target(), Creature::Undead);
    assert!(voxelcraft::world::jukebox::is_skeleton(MobKind::Pillager));
    assert!(!voxelcraft::world::jukebox::is_skeleton(MobKind::Skeleton));
    // Tags no pack touches keep the built-in tables.
    assert_eq!(game_tags::entity(EntityTag::FrogFood, MobKind::Slime), None);

    // `/reload` without the pack.
    manager.reload_with(&["vanilla"]);
    assert_eq!(mining::break_time(Block::DIRT, wood), dirt_by_pickaxe);
    assert!(mining::can_harvest(Block::STONE, iron));
    assert_eq!(game_tags::infiniburn(Block::PLANKS, Dimension::Overworld), None);
    assert_eq!(MobKind::Pig.enchant_target(), Creature::Other);
    assert!(voxelcraft::world::jukebox::is_skeleton(MobKind::Skeleton));
    // And with it again.
    manager.reload_with(&["vanilla", "file/tags"]);
    assert!(!mining::can_harvest(Block::STONE, iron));
    let _ = std::fs::remove_dir_all(&dir);
}
