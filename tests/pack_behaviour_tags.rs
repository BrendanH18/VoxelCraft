//! v1.8 Track 2: data packs' tags wherever Java 26.3's code reads them
//! (DEF-05): the entity type, block, item and biome tags the game behaves
//! by, `/fillbiome replace #tag` and `/execute if biome` with a pack's
//! biome tag, and a LAN guest digging by its host's tool tags (LAN tag
//! 22). The built-in data alone builds no tables, so every check keeps the
//! game's own answer. See `docs/verification/2026-12-07-v1.8-track-2-tags.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
mod common;

use common::{lock, pack, world_dir};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::datapack::game_tags::{self, BiomeTag, BlockTag, EntityTag, ItemTag};
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::lan::Packet;
use voxelcraft::mining;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::biome::Biome;
use voxelcraft::world::block::{Block, STATE_CAPACITY};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

/// Whether any table answers for any id: none should while the packs
/// leave every tag as the built-in data resolves it.
fn any_table() -> Option<String> {
    for tag in EntityTag::ALL {
        if let Some(k) = MobKind::ALL.iter().find(|k| game_tags::entity(*tag, **k).is_some()) {
            return Some(format!("{tag:?} {k:?}"));
        }
        if game_tags::player(*tag).is_some() {
            return Some(format!("{tag:?} player"));
        }
    }
    for tag in BlockTag::ALL {
        if let Some(i) = (0..STATE_CAPACITY).find(|i| game_tags::block(*tag, Block(*i as u16)).is_some()) {
            return Some(format!("{tag:?} state {i}"));
        }
    }
    for tag in ItemTag::ALL {
        if let Some(i) = (0..=u16::MAX).find(|i| game_tags::item(*tag, Item(*i)).is_some()) {
            return Some(format!("{tag:?} item {i}"));
        }
    }
    for tag in BiomeTag::ALL {
        if let Some(b) = Biome::ALL.iter().find(|b| game_tags::biome(*tag, **b).is_some()) {
            return Some(format!("{tag:?} {b:?}"));
        }
    }
    for plant in [Block::POPPY, Block::SUGAR_CANE, Block::CACTUS, Block::DEAD_BUSH] {
        for below in [Block::STONE, Block::DIRT, Block::SAND, Block::GRASS] {
            if game_tags::plant_support(plant, below).is_some() {
                return Some(format!("{plant:?} on {below:?}"));
            }
        }
    }
    if game_tags::infiniburn(Block::NETHERRACK, Dimension::Overworld).is_some() {
        return Some("infiniburn".into());
    }
    None
}

#[test]
fn the_built_in_tags_build_no_tables_and_change_nothing() {
    let _held = lock();
    let dir = world_dir("pack-behaviour", "builtin");
    // A pack that repeats what the built-in tags hold changes nothing.
    pack(
        &dir,
        "same",
        &[
            ("data/minecraft/tags/block/climbable.json", r#"{"values":["minecraft:ladder"]}"#),
            ("data/minecraft/tags/item/cow_food.json", r#"{"values":["minecraft:wheat"]}"#),
            ("data/minecraft/tags/entity_type/raiders.json", r#"{"values":["minecraft:pillager"]}"#),
            ("data/minecraft/tags/worldgen/biome/is_savanna.json", r#"{"values":["minecraft:savanna"]}"#),
        ],
    );
    datapack::active::reset();
    assert_eq!(any_table(), None, "the built-in data alone");
    let manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert!(datapack::active::active().is_some(), "the pack is installed");
    assert_eq!(any_table(), None, "a pack that changes no tag");
    assert_eq!(datapack::active::lan_tags_payload(), serde_json::json!({}));
    // Every tag the game reads resolves as Java's built-in data has it.
    // 26.4 declares the consumable avoidance key without shipping a file.
    for (kind, tag) in game_tags::read_tags() {
        if (kind, tag) == ("block", "consumable_does_not_teleport_to") {
            assert!(datapack::active::builtin_tag(kind, tag).is_none());
            continue;
        }
        assert!(datapack::active::builtin_tag(kind, tag).is_some(), "{kind} tag {tag} isn't in the built-in data");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn heightmap_pack(dir: &std::path::Path) {
    pack(
        dir,
        "heights",
        &[
            (
                "data/minecraft/tags/block/blocks_motion_in_heightmap.json",
                r#"{"replace":true,"values":["minecraft:torch"]}"#,
            ),
            (
                "data/minecraft/tags/block/blocks_motion_in_heightmap_no_leaves.json",
                r#"{"replace":true,"values":["minecraft:dirt"]}"#,
            ),
        ],
    );
}

#[test]
fn the_two_heightmap_tags_can_be_replaced_independently_and_neither_removes_fluids() {
    use voxelcraft::world::heightmap::Heightmap::*;
    use voxelcraft::world::terrain::Generation;
    use voxelcraft::world::world_type::{WorldKind, WorldOptions};
    let _held = lock();
    let dir = world_dir("pack-behaviour", "heightmaps");
    heightmap_pack(&dir);
    let mut blocks = ChunkData::Uniform(Block::AIR);
    blocks.set(0, 1, 0, Block::DIRT);
    blocks.set(0, 2, 0, Block::STONE);
    blocks.set(0, 3, 0, Block::TORCH);
    let mut column = World::new_remote(Arc::new(Generator::new(1)), 2);
    column.receive_chunk(IVec3::ZERO, Arc::new(blocks));
    let heights =
        || [WorldSurface, OceanFloor, MotionBlocking, MotionBlockingNoLeaves].map(|m| column.heightmap(m, 0, 0));
    assert_eq!(heights(), [4, 3, 3, 3]);

    // Prime the weather heights before installing the pack. No block
    // changes between the three sets of queries.
    let plains = Arc::new(WorldOptions::new(WorldKind::Flat(Default::default())));
    let generator = Generator::with_options(7, Dimension::Overworld, Generation::LATEST, plains);
    let mut world = World::new_remote(Arc::new(generator), 2);
    world.load_test_column(glam::IVec2::ZERO, 64);
    let p = IVec3::new(8, 65, 8);
    assert!(world.set_block(p + 3 * IVec3::Y, Block::GLASS));
    assert!(world.set_block(p + 3 * IVec3::Y + IVec3::X, Block::STONE));
    assert!(world.set_block(p + IVec3::Z, Block::TORCH));
    assert!(world.set_block(p - IVec3::Z, Block::LIGHT.with_water(true)));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while world.snow_line_at(p.x, p.z).is_none() {
        assert!(std::time::Instant::now() < deadline);
        world.update_background();
        std::thread::yield_now();
    }
    world.raining = true;
    let check_builtin = || {
        assert_eq!(world.weather_surface(8, 8), Some(68));
        assert!(!world.rains_on(p));
        assert!(world.rains_on(p + IVec3::Z));
        assert_eq!(world.weather_surface(8, 7), Some(65));
    };
    check_builtin();
    let mut manager = common::install(&dir);
    assert_eq!(heights(), [4, 4, 4, 2]);
    assert_eq!(world.weather_surface(8, 8), None);
    assert!(world.rains_on(p), "the pack removed glass");
    assert_eq!(world.weather_surface(9, 8), None);
    assert!(!world.rains_on(p + IVec3::X), "the untagged stone still blocks sky");
    assert!(!world.rains_on(p + IVec3::Z), "the pack added torches");
    assert_eq!(world.weather_surface(8, 7), Some(65), "fluids always count");
    assert!(OceanFloor.includes(Block::TORCH));
    assert!(MotionBlocking.includes(Block::TORCH));
    assert!(!MotionBlockingNoLeaves.includes(Block::TORCH));
    assert!(!MotionBlocking.includes(Block::DIRT));
    assert!(MotionBlockingNoLeaves.includes(Block::DIRT));
    for b in [Block::WATER, Block::LAVA, Block::LEAVES.with_water(true)] {
        assert!(!OceanFloor.includes(b));
        assert!(MotionBlocking.includes(b));
        assert!(MotionBlockingNoLeaves.includes(b));
    }
    manager.reload_with(&["vanilla"]).unwrap();
    assert_eq!(heights(), [4, 3, 3, 3]);
    check_builtin();
    assert!(!MotionBlocking.includes(Block::TORCH));
    assert!(OceanFloor.includes(Block::DIRT));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn first_herds_read_the_live_heightmap_only_from_generation_13() {
    use voxelcraft::entity::MobWorld;
    use voxelcraft::physics::BlockSource;
    use voxelcraft::world::terrain::Generation;

    // Grass is a good spawn floor. The pack only counts the dirt below
    // it, so the new candidate feet are inside a solid grass block.
    struct Pasture(Generation);
    impl BlockSource for Pasture {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(match p.y {
                ..=62 => Block::DIRT,
                63 => Block::GRASS,
                _ => Block::AIR,
            })
        }
    }
    impl MobWorld for Pasture {
        fn terrain_generation(&self) -> Generation {
            self.0
        }
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(63)
        }
        fn exposed(&self, p: IVec3) -> bool {
            p.y >= 64
        }
    }
    let _held = lock();
    let count = |generation| {
        let mut e = Entities::new(42);
        for x in 0..64 {
            e.spawn_mobs_for_chunk_generation(&Pasture(generation), glam::IVec2::new(x, 0));
        }
        e.mobs.len()
    };
    let normal = count(Generation::V13);
    assert!(normal > 0);
    let dir = world_dir("pack-behaviour", "herd-heightmaps");
    heightmap_pack(&dir);
    let mut manager = common::install(&dir);
    assert_eq!(count(Generation::V13), 0);
    assert_eq!(count(Generation::V12), normal);
    manager.reload_with(&["vanilla"]).unwrap();
    assert_eq!(count(Generation::V13), normal);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn heightmap_pack_does_not_change_regenerated_chunks() {
    use voxelcraft::world::terrain::Generation;
    use voxelcraft::world::world_type::{FlatSettings, WorldKind, WorldOptions};
    let _held = lock();
    let dir = world_dir("pack-behaviour", "generation-heights");
    let mut manager = common::install(&dir);
    let generator = |seed, dimension, kind| {
        let options = Arc::new(WorldOptions { kind, structures: false });
        Generator::with_options(seed, dimension, Generation::V13, options)
    };

    // Pale moss, Nether fungi and chorus all depend on placement heights.
    // Use fresh generators so cached decorations cannot mask a difference.
    let samples = [
        (42, Dimension::Overworld, WorldKind::SingleBiome(Biome::PaleGarden.into()), IVec3::new(0, 2, 0)),
        (31, Dimension::Nether, WorldKind::Default, IVec3::new(3, 2, 0)),
        (0, Dimension::End, WorldKind::Default, IVec3::new(32, 1, 8)),
    ];
    let before = samples.each_ref().map(|(seed, dim, kind, at)| generator(*seed, *dim, kind.clone()).generate(*at));

    let flat = || {
        let settings = FlatSettings { biome: Biome::SnowyPlains.into(), features: true, ..Default::default() };
        generator(42, Dimension::Overworld, WorldKind::Flat(settings))
    };
    let flat_pos = IVec3::new(0, -2, 0);
    let original = flat();
    let snowy = original.generate(flat_pos);
    let spawn = original.find_spawn();
    // This generator caches its layer heights now but first decorates
    // and searches for spawn after the pack switch.
    let cached = flat();

    heightmap_pack(&dir);
    manager.reload_with(&["vanilla", "file/heights"]).unwrap();
    assert_eq!(game_tags::block(BlockTag::BlocksMotionInHeightmap, Block::GRASS), Some(false));
    for ((seed, dim, kind, at), expected) in samples.into_iter().zip(before) {
        let reopened = generator(seed, dim, kind);
        assert!(ChunkData::diff(&expected, &reopened.generate(at), 0).is_some(), "{dim:?} at {at}");
    }
    for g in [&cached, &flat()] {
        assert_eq!(g.column(0, 0).height, -61);
        assert!(ChunkData::diff(&snowy, &g.generate(flat_pos), 0).is_some(), "flat at {flat_pos}");
        assert_eq!(g.find_spawn(), spawn);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn support_tags_do_not_change_regenerated_flat_chunks() {
    use BlockTag::{
        CannotSupportSnowLayer, SoulFireBaseBlocks, SupportOverrideSnowLayer, SupportsBamboo, SupportsChorusPlant,
        SupportsVegetation,
    };
    use voxelcraft::world::chunk::CHUNK_VOLUME;
    use voxelcraft::world::terrain::Generation::{V12, V13};
    use voxelcraft::world::world_type::{FlatSettings, WorldKind, WorldOptions};
    use voxelcraft::world::{end_blocks as eb, nether_biome_blocks as nb, overworld_blocks as ob};

    let _held = lock();
    let dir = world_dir("pack-behaviour", "generation-support");
    let mut manager = common::install(&dir);
    let low = IVec3::new(0, -2, 0);
    let valley = "bedrock,100*netherrack,6*soul_soil;soul_sand_valley";
    // Replace one tag at a time, removing a support or adding one.
    // Generation 12's original counts ensure each sample exercises its tag.
    for (tag, layers, pos, block, value, legacy_changes) in [
        (SupportsChorusPlant, "end_stone;end_highlands", low, eb::CHORUS_PLANT, "stone", 310),
        (SupportsVegetation, "bedrock,2*dirt,grass_block;plains", low, Block::TALL_GRASS, "stone", 383),
        (SupportsVegetation, "bedrock,2*dirt,stone;plains", low, Block::TALL_GRASS, "stone", 383),
        (SupportsBamboo, "bedrock,2*dirt,grass_block;bamboo_jungle", low, ob::BAMBOO, "stone", 8100),
        (CannotSupportSnowLayer, "bedrock,2*dirt,grass_block;snowy_plains", low, ob::SNOW_LAYER, "grass_block", 1988),
        (SupportOverrideSnowLayer, "bedrock,2*dirt,stone_slab;snowy_plains", low, ob::SNOW_LAYER, "stone_slab", 1024),
        (SoulFireBaseBlocks, valley, IVec3::ONE, nb::SOUL_FIRE, "stone", 6),
    ] {
        let flat = FlatSettings { features: true, ..FlatSettings::default().with_text(layers) };
        let soil = flat.layers.last().unwrap().block;
        let options = Arc::new(WorldOptions { kind: WorldKind::Flat(flat), structures: false });
        let generator = |generation| Generator::with_options(12345, Dimension::Overworld, generation, options.clone());
        let live = || if block == eb::CHORUS_PLANT { eb::supports_chorus(soil) } else { block.can_stay_on(soil) };
        let supported = live();
        let before = generator(V13).generate(pos);
        let old = generator(V12).generate(pos);
        assert_eq!(before.contains(block), supported, "{tag:?} on {layers}");
        // Only the layer heights have been cached when the pack changes.
        let cached = generator(V13);
        let height = cached.column(0, 0).height;
        let file = format!("data/minecraft/tags/block/{}.json", tag.name());
        let json = format!(r#"{{"replace":true,"values":["minecraft:{value}"]}}"#);
        pack(&dir, "support", &[(&file, &json)]);
        manager.reload_with(&["vanilla", "file/support"]).unwrap();
        assert!(!game_tags::block_changed(BlockTag::BlocksMotionInHeightmap));
        assert!(!game_tags::block_changed(BlockTag::BlocksMotionInHeightmapNoLeaves));
        assert_ne!(live(), supported, "{tag:?} on {layers}");
        for g in [&cached, &generator(V13)] {
            assert_eq!(g.column(0, 0).height, height, "{tag:?} on {layers}");
            assert!(ChunkData::diff(&before, &g.generate(pos), 0).is_some(), "{tag:?} on {layers}");
        }
        let changes = ChunkData::diff(&old, &generator(V12).generate(pos), CHUNK_VOLUME).unwrap();
        assert_eq!(changes.len(), legacy_changes, "{tag:?} on {layers}");
        assert_ne!(live(), supported, "{tag:?} on {layers}");
        manager.reload_with(&["vanilla"]).unwrap();
        assert_eq!(live(), supported, "{tag:?} on {layers}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn support_tags_do_not_change_regenerated_noise_chunks() {
    use voxelcraft::world::terrain::Generation::{V12, V13};
    use voxelcraft::world::world_type::{WorldKind, WorldOptions};

    let _held = lock();
    let dir = world_dir("pack-behaviour", "noise-support");
    let mut manager = common::install(&dir);
    let samples = [
        (42, Dimension::Overworld, WorldKind::SingleBiome(Biome::Plains.into()), IVec3::new(0, 2, 0)),
        (42, Dimension::Overworld, WorldKind::SingleBiome(Biome::PaleGarden.into()), IVec3::new(0, 2, 0)),
        (42, Dimension::Overworld, WorldKind::SingleBiome(Biome::BambooJungle.into()), IVec3::new(0, 2, 0)),
        (31, Dimension::Nether, WorldKind::Default, IVec3::new(3, 2, 0)),
    ];
    let generate = |(seed, dim, kind, at): &(u64, Dimension, WorldKind, IVec3)| {
        let options = Arc::new(WorldOptions { kind: kind.clone(), structures: false });
        [V12, V13].map(|version| Generator::with_options(*seed, *dim, version, options.clone()).generate(*at))
    };
    let before = samples.each_ref().map(generate);
    let empty = r#"{"replace":true,"values":[]}"#;
    pack(
        &dir,
        "support",
        &[
            ("data/minecraft/tags/block/supports_vegetation.json", empty),
            ("data/minecraft/tags/block/supports_bamboo.json", empty),
            ("data/minecraft/tags/block/supports_crimson_roots.json", empty),
        ],
    );
    manager.reload_with(&["vanilla", "file/support"]).unwrap();
    for (sample, [old, expected]) in samples.iter().zip(before) {
        let [legacy, reopened] = generate(sample);
        assert!(ChunkData::diff(&old, &legacy, 0).is_none(), "expected a change in generation 12 at {sample:?}");
        assert!(ChunkData::diff(&expected, &reopened, 0).is_some(), "changed generation 13 at {sample:?}");
    }

    // The same bamboo feature run by /place still uses the active pack.
    let mut world = World::new_remote(Arc::new(Generator::new(42)), 2);
    let mut chunk = ChunkData::Uniform(Block::AIR);
    chunk.set(8, 0, 8, Block::GRASS);
    world.receive_chunk(IVec3::ZERO, Arc::new(chunk));
    let p = IVec3::new(8, 1, 8);
    assert_eq!(world.place_feature("bamboo_no_podzol", p), Some(true));
    assert_eq!(world.get_block(p), Some(Block::AIR));
    manager.reload_with(&["vanilla"]).unwrap();
    assert_eq!(world.place_feature("bamboo_no_podzol", p), Some(true));
    assert_eq!(world.get_block(p), Some(voxelcraft::world::overworld_blocks::BAMBOO));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_block_tags_change_plants_climbing_and_blocks_until_reload() {
    let _held = lock();
    let dir = world_dir("pack-behaviour", "blocks");
    pack(
        &dir,
        "blocks",
        &[
            ("data/minecraft/tags/block/supports_vegetation.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/supports_sugar_cane.json", r#"{"replace":true,"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/climbable.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/beacon_base_blocks.json", r#"{"replace":true,"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/wither_immune.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/guarded_by_piglins.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/supports_chorus_plant.json", r#"{"values":["minecraft:stone"]}"#),
        ],
    );
    assert!(!Block::POPPY.can_stay_on(Block::STONE));
    assert!(Block::SUGAR_CANE.can_stay_on(Block::SAND));
    assert!(!Block::DEAD_BUSH.can_stay_on(Block::STONE));
    assert!(!Block::NETHER_WART.can_stay_on(Block::STONE));
    assert!(!Block::STONE.is_climbable());
    assert!(voxelcraft::world::beacon::is_base(Block::IRON_BLOCK));
    assert!(voxelcraft::entity::wither::can_destroy(Block::STONE));

    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    // `#supports_vegetation`: a poppy stands on stone, and still on grass.
    assert!(Block::POPPY.can_stay_on(Block::STONE));
    assert!(Block::POPPY.can_stay_on(Block::GRASS));
    // `#supports_sugar_cane` replaced: stone only, and cane on cane.
    assert!(Block::SUGAR_CANE.can_stay_on(Block::STONE));
    assert!(!Block::SUGAR_CANE.can_stay_on(Block::SAND));
    assert!(Block::SUGAR_CANE.can_stay_on(Block::SUGAR_CANE));
    // `#supports_dry_vegetation` holds `#supports_vegetation`, so a dead
    // bush takes the change too; nether wart's tag holds neither.
    assert!(Block::DEAD_BUSH.can_stay_on(Block::STONE));
    assert!(!Block::NETHER_WART.can_stay_on(Block::STONE));
    assert!(Block::STONE.is_climbable());
    assert!(Block::LADDER.is_climbable());
    assert!(voxelcraft::world::beacon::is_base(Block::STONE));
    assert!(!voxelcraft::world::beacon::is_base(Block::IRON_BLOCK));
    assert!(!voxelcraft::entity::wither::can_destroy(Block::STONE));
    assert!(voxelcraft::entity::nether::guarded_by_piglins(Block::STONE));
    assert!(voxelcraft::world::end_blocks::supports_chorus(Block::STONE));
    assert!(!voxelcraft::world::end_blocks::supports_chorus_flower(Block::STONE));

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(!Block::POPPY.can_stay_on(Block::STONE));
    assert!(!Block::DEAD_BUSH.can_stay_on(Block::STONE));
    assert!(Block::SUGAR_CANE.can_stay_on(Block::SAND));
    assert!(!Block::STONE.is_climbable());
    assert!(voxelcraft::world::beacon::is_base(Block::IRON_BLOCK));
    assert!(voxelcraft::entity::wither::can_destroy(Block::STONE));
    assert!(!voxelcraft::entity::nether::guarded_by_piglins(Block::STONE));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_item_and_entity_tags_change_foods_piglins_and_mounts_until_reload() {
    let _held = lock();
    let dir = world_dir("pack-behaviour", "items");
    pack(
        &dir,
        "items",
        &[
            ("data/minecraft/tags/item/cow_food.json", r#"{"values":["minecraft:stick"]}"#),
            ("data/minecraft/tags/item/piglin_loved.json", r#"{"values":["minecraft:stick"]}"#),
            ("data/minecraft/tags/item/beacon_payment_items.json", r#"{"replace":true,"values":["minecraft:stick"]}"#),
            ("data/minecraft/tags/item/lectern_books.json", r#"{"values":["minecraft:book"]}"#),
            ("data/minecraft/tags/entity_type/can_wear_horse_armor.json", r#"{"values":["minecraft:cow"]}"#),
            ("data/minecraft/tags/entity_type/raiders.json", r#"{"values":["minecraft:cow"]}"#),
        ],
    );
    assert!(!MobKind::Cow.breeding_food(Item::STICK));
    assert!(!voxelcraft::entity::nether::is_loved(Item::STICK));
    assert!(voxelcraft::world::beacon::is_payment(Item::DIAMOND));
    assert!(!voxelcraft::content::books::lectern_book(Item::BOOK));
    assert!(!voxelcraft::entity::mounts::wears_horse_armor(MobKind::Cow));

    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert!(MobKind::Cow.breeding_food(Item::STICK));
    assert!(MobKind::Mooshroom.breeding_food(Item::STICK), "mooshrooms read #cow_food too");
    assert!(MobKind::Cow.breeding_food(Item::WHEAT));
    assert!(!MobKind::Sheep.breeding_food(Item::STICK));
    assert!(voxelcraft::entity::nether::is_loved(Item::STICK));
    assert!(voxelcraft::world::beacon::is_payment(Item::STICK));
    assert!(!voxelcraft::world::beacon::is_payment(Item::DIAMOND));
    assert!(voxelcraft::content::books::lectern_book(Item::BOOK));
    assert!(voxelcraft::entity::mounts::wears_horse_armor(MobKind::Cow));
    assert!(voxelcraft::entity::mounts::wears_horse_armor(MobKind::Horse));
    assert_eq!(game_tags::entity(EntityTag::Raiders, MobKind::Cow), Some(true));
    assert_eq!(game_tags::entity(EntityTag::Raiders, MobKind::Pillager), None);

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(!MobKind::Cow.breeding_food(Item::STICK));
    assert!(!voxelcraft::entity::nether::is_loved(Item::STICK));
    assert!(voxelcraft::world::beacon::is_payment(Item::DIAMOND));
    assert!(!voxelcraft::entity::mounts::wears_horse_armor(MobKind::Cow));
    let _ = std::fs::remove_dir_all(&dir);
}

fn command_world() -> World {
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
    let feet = DVec3::new(8.5, 150.0, 8.5);
    for _ in 0..10_000 {
        world.update(feet);
        if world.is_loaded(IVec3::new(1, 141, 1)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(world.is_loaded(IVec3::new(1, 141, 1)));
    world
}

fn run(world: &mut World, line: &str) -> Reply {
    let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(8.5, 150.0, 8.5));
    let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut session }];
    let mut entities = Entities::new(1);
    let rules = GameRules::default();
    let levels = vec![LevelRef { dimension: Dimension::Overworld, world, entities: &mut entities }];
    let mut server = Server::new(players, Dimension::Overworld, levels, &rules, 7);
    server.run(0, PermissionLevel::Owners, line)
}

#[test]
fn pack_biome_tags_reach_fillbiome_execute_predicates_and_spawns() {
    let _held = lock();
    let dir = world_dir("pack-behaviour", "biomes");
    let mut world = command_world();
    let at = IVec3::new(1, 141, 1);
    let generated = world.biome_name_at(at).to_string();
    let other = if generated == "desert" { "badlands" } else { "desert" };
    pack(
        &dir,
        "biomes",
        &[
            ("data/demo/tags/worldgen/biome/here.json", &format!(r#"{{"values":["minecraft:{generated}"]}}"#)),
            ("data/minecraft/tags/worldgen/biome/is_savanna.json", r#"{"values":["minecraft:plains"]}"#),
        ],
    );
    let missing = run(&mut world, &format!("fillbiome 0 140 0 3 143 3 {other} replace #demo:here"));
    assert!(missing.errors[0].starts_with("Can't find tag 'demo:here' of type 'minecraft:worldgen/biome'"));
    assert_eq!(
        voxelcraft::content::wolf_variant::for_biome("plains"),
        voxelcraft::content::wolf_variant::WolfVariant::default()
    );

    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    let reply = run(&mut world, "execute if biome 1 141 1 #demo:here");
    assert_eq!(reply.errors, Vec::<String>::new());
    assert_eq!(reply.feedback, ["Test passed"]);
    // Predicates (`location_check`'s biomes) read the pack's tag too.
    assert!(voxelcraft::loot_data::tagged("worldgen/biome", "#demo:here", &generated));
    assert!(voxelcraft::loot_data::tagged("worldgen/biome", "#minecraft:is_savanna", "plains"));
    let reply = run(&mut world, &format!("fillbiome 0 140 0 3 143 3 {other} replace #demo:here"));
    assert_eq!(reply.errors, Vec::<String>::new());
    assert_eq!(world.biome_name_at(at), other);
    let reply = run(&mut world, "execute if biome 1 141 1 #demo:here");
    assert!(!reply.errors.is_empty(), "the biome left the tag");
    // A spotted wolf spawns where a pack's `#is_savanna` says.
    assert_eq!(game_tags::biome(BiomeTag::IsSavanna, Biome::Plains), Some(true));
    assert_eq!(
        voxelcraft::content::wolf_variant::for_biome("plains"),
        voxelcraft::content::wolf_variant::for_biome("savanna")
    );

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(!voxelcraft::loot_data::tagged("worldgen/biome", "#minecraft:is_savanna", "plains"));
    let gone = run(&mut world, "execute if biome 1 141 1 #demo:here");
    assert!(gone.errors[0].starts_with("Can't find tag 'demo:here'"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lan_guest_digs_and_harvests_by_the_hosts_tool_tags() {
    let _held = lock();
    let dir = world_dir("pack-behaviour", "lan");
    pack(
        &dir,
        "tools",
        &[
            ("data/minecraft/tags/block/mineable/pickaxe.json", r#"{"values":["minecraft:dirt"]}"#),
            ("data/minecraft/tags/block/needs_diamond_tool.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/climbable.json", r#"{"values":["minecraft:stone"]}"#),
        ],
    );
    let wood = Some(Item::tool(ToolKind::Pickaxe, Tier::Wood));
    let iron = Some(Item::tool(ToolKind::Pickaxe, Tier::Iron));
    let dirt_by_pickaxe = mining::break_time(Block::DIRT, wood);

    // The host installs the pack and sends its changed tags (tag 22).
    let manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    let payload = datapack::active::lan_tags_payload();
    assert!(payload["block"]["mineable/pickaxe"].as_array().unwrap().contains(&serde_json::json!("dirt")));
    assert!(payload["block"]["incorrect_for_iron_tool"].as_array().unwrap().contains(&serde_json::json!("stone")));
    assert!(payload.get("item").is_none(), "only the tags the packs change");
    let bytes = serde_json::to_vec(&payload).unwrap();
    assert!(bytes.len() <= voxelcraft::lan::PACK_PART_BYTES);
    let wire = Packet::PackTags { last: true, bytes }.encode().unwrap();

    // The guest has the built-in data until the parts arrive.
    datapack::active::reset();
    assert_eq!(mining::break_time(Block::DIRT, wood), dirt_by_pickaxe);
    assert!(mining::can_harvest(Block::STONE, iron));
    let Ok(Packet::PackTags { last: true, bytes }) = Packet::decode(&wire[4..]) else { panic!("a tag-22 part") };
    let mut remote = datapack::active::Remote::default();
    remote.set_tags(&serde_json::from_slice(&bytes).unwrap());
    remote.install();
    // Its own digging and harvest check now follow the host's tags.
    assert!(mining::break_time(Block::DIRT, wood) < dirt_by_pickaxe);
    assert!(!mining::can_harvest(Block::STONE, iron));
    assert!(mining::can_harvest(Block::STONE, Some(Item::tool(ToolKind::Pickaxe, Tier::Diamond))));
    assert!(Block::STONE.is_climbable());
    // A host back on the built-in data sends an empty payload.
    remote.set_tags(&serde_json::json!({}));
    remote.install();
    assert_eq!(mining::break_time(Block::DIRT, wood), dirt_by_pickaxe);
    assert!(mining::can_harvest(Block::STONE, iron));
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.14 leftovers, second review: `Projectile.isPickable` is
/// `#redirectable_projectile`, so a pack that puts snowballs in it lets a
/// spectator's crosshair stop at them, each box a block bigger.
#[test]
fn a_pack_makes_other_projectiles_pickable() {
    use voxelcraft::entity::Rng;
    use voxelcraft::entity::thrown::{Kind, Thrown};
    use voxelcraft::rules::GameMode;
    use voxelcraft::spectating;
    let _held = lock();
    let dir = world_dir("pack-behaviour", "projectiles");
    let values = r#"{"values":["minecraft:snowball","minecraft:experience_bottle"]}"#;
    pack(&dir, "projectiles", &[("data/minecraft/tags/entity_type/redirectable_projectile.json", values)]);
    let mut e = Entities::new(1);
    let at = DVec3::new(2.0, 101.62, 0.9);
    for kind in [Kind::Egg, Kind::Snowball, Kind::LlamaSpit, Kind::ExperienceBottle, Kind::WindCharge] {
        e.thrown.push(Thrown::dispensed(kind, at, DVec3::X, 0.05, 0.0, &mut Rng::new(1)));
    }
    let kinds = |e: &Entities| -> Vec<&str> { e.passing(&[]).map(|p| e.sight(&[], p).unwrap().kind).collect() };
    assert_eq!(kinds(&e), ["wind_charge"]);
    let manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert_eq!(kinds(&e), ["snowball", "experience_bottle", "wind_charge"]);
    e.thrown.truncate(2);
    let mut me = PlayerSession::new(PlayerId::HOST, DVec3::new(0.0, 100.0, 0.0));
    me.set_mode(GameMode::Spectator);
    (me.player.yaw, me.player.pitch) = (0.0, 0.0);
    let generator = Generator::for_dimension(1, Dimension::Overworld);
    let world = World::new_headless(Arc::new(generator), Default::default(), 2);
    let sees = || spectating::seen(&world, &e, &me, std::iter::empty::<((), &PlayerSession)>()).is_some();
    assert!(sees());
    datapack::active::reset();
    assert!(!sees());
    let _ = std::fs::remove_dir_all(&dir);
}
