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

    manager.reload_with(&["vanilla"]).unwrap();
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

    manager.reload_with(&["vanilla"]).unwrap();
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

    manager.reload_with(&["vanilla"]).unwrap();
    e.mobs[0].sheared = false;
    assert_eq!(e.use_on_sheep(0, DyeColor::Green.dye()), Some(false));
    assert_eq!(e.mobs[0].wool_color, DyeColor::Green);
    assert!(!game_tags::item_or(ItemTag::SheepWoolDyes, Item::STICK, || false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pack_changes_block_sound_sets_and_sounds_wooden_until_reload() {
    use voxelcraft::datapack::sound_sets;
    let _held = lock();
    datapack::active::reset();
    assert!(sound_sets::changed("wood").is_none());
    assert!(sound_sets::wooden("wood") && sound_sets::wooden("bamboo_wood") && !sound_sets::wooden("stone"));

    let dir = world_dir("sound-sets");
    pack(
        &dir,
        "sounds",
        &[
            // The built-in `stone` set as Java writes it: no change.
            (
                "data/minecraft/block_sound_set/stone.json",
                r#"{"break_sound":"minecraft:block.stone.break","step_sound":"minecraft:block.stone.step","place_sound":"minecraft:block.stone.place","hit_sound":"minecraft:block.stone.hit","fall_sound":"minecraft:block.stone.fall"}"#,
            ),
            (
                "data/minecraft/block_sound_set/wood.json",
                r#"{"pitch":1.5,"break_sound":"minecraft:block.glass.break"}"#,
            ),
            ("data/minecraft/block_sound_set/wool.json", r#"{"volume":20}"#),
            ("data/minecraft/tags/block_sound_set/sounds_wooden.json", r#"{"values":["minecraft:stone"]}"#),
        ],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    assert!(sound_sets::changed("stone").is_none(), "the same as the built-in set");
    let wood = sound_sets::changed("wood").expect("a pack's wood set");
    assert_eq!((wood.volume, wood.pitch), (1.0, 1.5));
    assert_eq!(wood.events[0].as_deref(), Some("block.glass.break"));
    assert!(wood.events[1..].iter().all(Option::is_none), "only the sounds the file names");
    assert!(sound_sets::changed("wool").is_none(), "a volume over 10 fails and the built-in set stands");
    let problems = manager.packs().validation_problems();
    assert!(problems.iter().any(|p| p.contains("block_sound_set minecraft:wool")), "{problems:?}");
    assert!(sound_sets::wooden("stone"), "a pack's #sounds_wooden");
    // A LAN guest gets the changed sets (LAN tag 42) and the tag (tag 22).
    assert_eq!(sound_sets::lan_payload()["wood"]["break_sound"], "block.glass.break");
    assert_eq!(
        datapack::active::lan_tags_payload()["block_sound_set"]["sounds_wooden"],
        serde_json::json!(["wood", "nether_wood", "stem", "cherry_wood", "bamboo_wood", "stone"])
    );

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(sound_sets::changed("wood").is_none());
    assert!(!sound_sets::wooden("stone"));
    assert_eq!(sound_sets::lan_payload(), serde_json::json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A one-player command server over a small headless world.
fn command(session: &mut voxelcraft::session::PlayerSession, line: &str) -> voxelcraft::commands::Reply {
    use voxelcraft::commands::{LevelRef, PlayerRef, Server};
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), std::sync::Arc::new(voxelcraft::world::chunk::ChunkData::Uniform(Block::AIR)));
    let mut world = voxelcraft::world::World::new_headless(
        std::sync::Arc::new(voxelcraft::world::terrain::Generator::new(1)),
        saved,
        2,
    );
    let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session }];
    let mut entities = Entities::new(1);
    let rules = voxelcraft::rules::GameRules::default();
    let levels = vec![LevelRef {
        dimension: voxelcraft::world::terrain::Dimension::Overworld,
        world: &mut world,
        entities: &mut entities,
    }];
    let mut server = Server::new(players, voxelcraft::world::terrain::Dimension::Overworld, levels, &rules, 7);
    server.run(0, voxelcraft::agent::PermissionLevel::Owners, line)
}

#[test]
fn effect_takes_a_packs_mob_effect_tag() {
    use voxelcraft::simulation::effects::Effect;
    let _held = lock();
    datapack::active::reset();
    let mut ada =
        voxelcraft::session::PlayerSession::new(voxelcraft::entity::PlayerId::HOST, DVec3::new(8.5, 150.0, 8.5));
    let missing = command(&mut ada, "effect give @s #demo:buffs");
    assert!(missing.errors[0].starts_with("Can't find tag 'demo:buffs' of type 'minecraft:mob_effect'"), "{missing:?}");

    let dir = world_dir("effects");
    pack(
        &dir,
        "effects",
        &[
            ("data/demo/tags/mob_effect/buffs.json", r#"{"values":["minecraft:speed","minecraft:haste"]}"#),
            ("data/demo/tags/mob_effect/none.json", r#"{"values":[]}"#),
        ],
    );
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    manager.install();
    let given = command(&mut ada, "effect give @s #demo:buffs 30 1");
    assert_eq!(given.errors, Vec::<String>::new());
    assert_eq!(given.feedback, ["Applied effect 2 to Ada"], "26.4's count of the effects that took");
    assert!(ada.vitals.effects.has(Effect::Speed) && ada.vitals.effects.has(Effect::Haste));
    assert_eq!(ada.vitals.effects.get(Effect::Haste).unwrap().ticks, 600);
    // Both already stronger or equal: nothing takes.
    let again = command(&mut ada, "effect give @s #demo:buffs 30 1");
    assert_eq!(
        again.errors,
        ["Unable to apply 2 effect(s) (Ada is either immune to effects, or has something stronger)"]
    );
    assert_eq!(command(&mut ada, "effect give @s #demo:none").errors, ["No effects were provided"]);
    assert_eq!(command(&mut ada, "effect clear @s minecraft:speed").feedback, ["Removed effect 1 from Ada"]);
    assert_eq!(command(&mut ada, "effect clear @s #demo:buffs").feedback, ["Removed effect 1 from Ada"]);
    assert_eq!(command(&mut ada, "effect clear @s #demo:buffs").errors, ["Ada doesn't have the requested effect(s)"]);
    manager.reload_with(&["vanilla"]).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// MC-312826: Java 26.4 puts `generic_kill` in `#bypasses_cooldown`, so
/// `/kill` lands even while the hurt cooldown holds a hit as large as its
/// own that Resistance turned away.
#[test]
fn kill_lands_through_the_hurt_cooldown() {
    let _held = lock();
    datapack::active::reset();
    let mut ada =
        voxelcraft::session::PlayerSession::new(voxelcraft::entity::PlayerId::HOST, DVec3::new(8.5, 150.0, 8.5));
    assert_eq!(command(&mut ada, "effect give @s resistance infinite 4 true").errors, Vec::<String>::new());
    let hit = command(&mut ada, "damage @s 340282346638528859811704183484516925440");
    assert_eq!(hit.errors, Vec::<String>::new());
    assert!(!ada.vitals.is_dead(), "Resistance V turns the hit away");
    let killed = command(&mut ada, "kill @s");
    assert_eq!(killed.feedback, ["Killed Ada"]);
    assert!(ada.vitals.is_dead());
}
