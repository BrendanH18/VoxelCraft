//! v1.9 Track 7: the tags Java 26.4 added that VoxelCraft's rules read
//! (DEF-05): the `pathfinding/*` block tags mobs path by, the `#swimmable`
//! fluid tag a player swims in, `#sheep_wool_dyes`, and the damage type
//! tags `#bypasses_cooldown` and `#cannot_hurt_perching_ender_dragon`. The
//! built-in data gives the game's own answers; a pack changes them until
//! the next reload. See
//! `docs/verification/2026-12-08-v1.9-track-7-packs-commands.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use glam::{DVec3, IVec3};
use voxelcraft::color::DyeColor;
use voxelcraft::datapack::game_tags::{self, ItemTag};
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::entity::path::{PathType, state_type};
use voxelcraft::entity::{Entities, MobKind};
use voxelcraft::item::Item;
use voxelcraft::physics::BlockSource;
use voxelcraft::player::{MoveInput, Player};
use voxelcraft::world::block::Block;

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
    let dir = std::env::temp_dir().join(format!("vc-pack-tags-26-4-{name}-{}", std::process::id()));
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

fn by_java_id(id: &str) -> Block {
    voxelcraft::java_registry::block(id, "").unwrap_or_else(|| panic!("no block for {id}"))
}

#[test]
fn pathfinding_tags_give_java_26_4_types_and_a_pack_changes_them_until_reload() {
    let _held = lock();
    datapack::active::reset();
    let stone = Block::STONE;
    let leaves = by_java_id("oak_leaves");
    let honey = by_java_id("honey_block");
    let wither_rose = by_java_id("wither_rose");
    assert_eq!(state_type(Some(stone)), PathType::Blocked);
    assert_eq!(state_type(Some(leaves)), PathType::Leaves);
    assert_eq!(state_type(Some(honey)), PathType::StickyHoney, "26.4 #pathfinding/sticky");
    assert_eq!(state_type(Some(wither_rose)), PathType::DamageCautious, "26.4 #pathfinding/damage_cautious");

    let dir = world_dir("pathfinding");
    pack(
        &dir,
        "paths",
        &[
            ("data/minecraft/tags/block/pathfinding/damaging.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/pathfinding/leaves.json", r#"{"replace":true,"values":[]}"#),
            ("data/minecraft/tags/block/pathfinding/sticky.json", r#"{"replace":true,"values":[]}"#),
        ],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert_eq!(state_type(Some(stone)), PathType::Damaging, "a pack's #pathfinding/damaging");
    assert_ne!(state_type(Some(leaves)), PathType::Leaves, "out of #pathfinding/leaves");
    assert_ne!(state_type(Some(honey)), PathType::StickyHoney, "out of #pathfinding/sticky");
    assert_eq!(state_type(Some(wither_rose)), PathType::DamageCautious, "an unchanged tag stands");

    manager.reload_with(&["vanilla"]);
    assert_eq!(state_type(Some(stone)), PathType::Blocked);
    assert_eq!(state_type(Some(leaves)), PathType::Leaves);
    assert_eq!(state_type(Some(honey)), PathType::StickyHoney);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A floor at y 63 with six blocks of `fluid` over the strip the player
/// swims along.
struct Pool(Block);

impl BlockSource for Pool {
    fn block(&self, p: IVec3) -> Option<Block> {
        Some(if p.y < 64 {
            Block::STONE
        } else if p.y < 70 && p.z == 0 && (-2..40).contains(&p.x) {
            self.0
        } else {
            Block::AIR
        })
    }
}

/// Whether a player sprinting forward under `fluid` starts to swim.
fn swims_in(fluid: Block) -> bool {
    let pool = Pool(fluid);
    let mut p = Player::new(DVec3::new(0.5, 66.0, 0.5));
    for _ in 0..3 {
        p.tick(MoveInput::default(), &pool);
    }
    for _ in 0..3 {
        p.tick(MoveInput { forward: 1.0, sprint: true, ..Default::default() }, &pool);
    }
    p.swimming
}

#[test]
fn swimmable_decides_which_fluids_a_player_swims_in_until_reload() {
    let _held = lock();
    datapack::active::reset();
    assert!(game_tags::swimmable(false) && !game_tags::swimmable(true));
    assert!(swims_in(Block::WATER), "water is #swimmable");
    assert!(!swims_in(Block::LAVA), "lava isn't");

    let dir = world_dir("swimmable");
    pack(
        &dir,
        "lava",
        &[("data/minecraft/tags/fluid/swimmable.json", r#"{"replace":true,"values":["minecraft:lava"]}"#)],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert!(!game_tags::swimmable(false) && game_tags::swimmable(true));
    assert!(!swims_in(Block::WATER), "a pack took water out");
    assert!(swims_in(Block::LAVA), "and put lava in");
    // A LAN guest gets the host's tag (LAN tag 22, v1.8 Track 2).
    assert_eq!(datapack::active::lan_tags_payload()["fluid"]["swimmable"], serde_json::json!(["lava"]));

    manager.reload_with(&["vanilla"]);
    assert!(swims_in(Block::WATER));
    assert!(!swims_in(Block::LAVA));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sheep_take_dyes_by_sheep_wool_dyes_until_reload() {
    let _held = lock();
    datapack::active::reset();
    let mut e = Entities::new(7);
    e.spawn(MobKind::Sheep, DVec3::ZERO);
    let red = DyeColor::Red.dye();
    assert_eq!(e.use_on_sheep(0, red), Some(false), "a dye in #sheep_wool_dyes");
    assert_eq!(e.mobs[0].wool_color, DyeColor::Red);

    let dir = world_dir("dyes");
    pack(
        &dir,
        "dyes",
        &[("data/minecraft/tags/item/sheep_wool_dyes.json", r#"{"replace":true,"values":["minecraft:blue_dye"]}"#)],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert_eq!(game_tags::item(ItemTag::SheepWoolDyes, red), Some(false));
    assert_eq!(e.use_on_sheep(0, DyeColor::Green.dye()), None, "out of the tag");
    assert_eq!(e.mobs[0].wool_color, DyeColor::Red);
    assert_eq!(e.use_on_sheep(0, DyeColor::Blue.dye()), Some(false));
    assert_eq!(e.mobs[0].wool_color, DyeColor::Blue);
    // `Sheep.mobInteract`: a sheared sheep takes no dye.
    e.mobs[0].sheared = true;
    e.mobs[0].wool_color = DyeColor::Red;
    assert_eq!(e.use_on_sheep(0, DyeColor::Blue.dye()), None);
    assert_eq!(e.mobs[0].wool_color, DyeColor::Red);

    manager.reload_with(&["vanilla"]);
    e.mobs[0].sheared = false;
    assert_eq!(e.use_on_sheep(0, DyeColor::Green.dye()), Some(false));
    assert_eq!(e.mobs[0].wool_color, DyeColor::Green);
    assert!(!game_tags::item_or(ItemTag::SheepWoolDyes, Item::STICK, || false));
    let _ = std::fs::remove_dir_all(&dir);
}
