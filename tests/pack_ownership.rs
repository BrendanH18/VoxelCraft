//! DEF-05. An install owns its derived tables and lazy caches. Readers
//! may outlive a replacement, but nothing keeps the old install forever.
mod common;

use std::sync::{Arc, Weak};

use glam::DVec3;
use voxelcraft::advancement::{self, PerTree};
use voxelcraft::content::mining;
use voxelcraft::crafting::{book::RecipeId, stonecutting};
use voxelcraft::datapack::active::{self, Remote, View};
use voxelcraft::datapack::{DataPackConfig, PackManager, game_loot, sound_sets};
use voxelcraft::entity::{Entities, PlayerId, path};
use voxelcraft::inventory::Stack;
use voxelcraft::item::{Item, ToolKind};
use voxelcraft::loot_data::NoEnv;
use voxelcraft::session::{PlayerSession, events::Trigger};
use voxelcraft::world::{World, block::Block, dispense_behavior, furnace::Furnace, terrain::Generator};

use common::{lock, pack, world_dir};

/// Different bytes at the same paths, as when editing one pack in place.
fn world(n: u8) -> PackManager {
    let dir = world_dir("ownership", &n.to_string());
    let item = if n.is_multiple_of(2) { "diamond" } else { "emerald" };
    pack(
        &dir,
        "ownership",
        &[
            ("data/minecraft/tags/block/climbable.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/pathfinding/open.json", r#"{"values":["minecraft:stone"]}"#),
            ("data/minecraft/tags/block/mineable/pickaxe.json", r#"{"values":["minecraft:dirt"]}"#),
            ("data/minecraft/dispense_behavior/default.json", r#"[{"type":"minecraft:place_block"}]"#),
            ("data/minecraft/block_sound_set/stone.json", &format!(r#"{{"break_sound":"demo:break_{n}"}}"#)),
            (
                "data/demo/recipe/craft.json",
                &r#"{"type":"crafting_shapeless","group":"group_N","ingredients":["minecraft:dirt"],"result":"minecraft:diamond"}"#.replace('N', &n.to_string()),
            ),
            (
                "data/demo/recipe/cut.json",
                &r#"{"type":"stonecutting","ingredient":"minecraft:dirt","result":{"id":"minecraft:ITEM","count":1}}"#.replace("ITEM", item),
            ),
            (
                "data/demo/advancement/root.json",
                &r#"{"criteria":{"x":{"trigger":"minecraft:tick"}},"display":{"icon":{"id":"minecraft:diamond"},"title":"Tree N","description":"d"}}"#.replace('N', &n.to_string()),
            ),
            (
                "data/demo/loot_table/outer.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table","value":"demo:inner"}]}]}"#,
            ),
            (
                "data/demo/loot_table/inner.json",
                &r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:ITEM"}]}]}"#.replace("ITEM", item),
            ),
        ],
    );
    let packs = PackManager::open(Some(&dir), &DataPackConfig::default());
    std::fs::remove_dir_all(dir).unwrap();
    packs
}

fn weak<T: ?Sized>(view: &View<T>) -> Weak<T> {
    let View::Shared(value) = view else { panic!("expected a pack value") };
    Arc::downgrade(value)
}

static TITLE: PerTree<String> = PerTree::new();

fn title() -> View<String> {
    advancement::per_tree(&TITLE, |tree| tree.iter().find(|a| a.key == "demo:root").unwrap().title.clone())
}

fn verify_tags() {
    assert!(Block::STONE.is_climbable());
    assert!(mining::mineable_by(Block::DIRT, ToolKind::Pickaxe));
    assert_eq!(path::state_type(Some(Block::STONE)), path::PathType::Open);
}

fn verify_builtin() {
    assert!(active::active().is_none());
    assert!(!Block::STONE.is_climbable());
    assert!(!mining::mineable_by(Block::DIRT, ToolKind::Pickaxe));
    assert_ne!(path::state_type(Some(Block::STONE)), path::PathType::Open);
    assert!(game_loot::lookup("demo:outer").is_none());
    assert!(sound_sets::changed("stone").is_none());
    assert!(dispense_behavior::changed_named("default").is_none());
    assert!(RecipeId::from_name("demo:craft").is_none());
    assert!(matches!(RecipeId::from_name("stick").unwrap().recipe(), Some(View::Builtin(_))));
    assert!(matches!(stonecutting::menu(Block::DIRT.into()), View::Builtin(_)));
    assert!(matches!(advancement::all(), View::Builtin(_)));
    assert!(advancement::by_key("demo:root").is_none());
}

/// All probes are weak. A stale one-entry cache also fails this check,
/// even if it would have been overwritten by the next lookup.
fn probes(n: u8) -> impl FnOnce() {
    verify_tags();
    let a = active::active().unwrap();
    let install = Arc::downgrade(&a);
    let files = Arc::downgrade(&a.packs);
    let tree = weak(&advancement::all());
    let label = title();
    assert_eq!(*label, format!("Tree {n}"));
    let label = weak(&label);
    let set = sound_sets::changed("stone").unwrap();
    assert_eq!(set.events[0], Some(format!("demo:break_{n}")));
    let set = Arc::downgrade(&set);
    let steps = Arc::downgrade(&dispense_behavior::changed_named("default").unwrap());
    let id = RecipeId::from_name("demo:craft").unwrap();
    let entry = Arc::downgrade(&id.pack().unwrap());
    let recipe = id.recipe().unwrap();
    assert_eq!(recipe.group.as_deref().unwrap(), format!("group_{n}"));
    let recipe = weak(&recipe);
    let menu = weak(&stonecutting::menu(Block::DIRT.into()));
    assert!(menu.ptr_eq(&weak(&stonecutting::menu(Block::DIRT.into()))));
    assert!(recipe.ptr_eq(&weak(&id.recipe().unwrap())));
    assert!(label.ptr_eq(&weak(&title())));
    let loot = Arc::downgrade(&game_loot::registries().unwrap());
    let inner = Arc::downgrade(&a.game_loot.registries.loot_tables["demo:inner"]);
    move || {
        assert!(install.upgrade().is_none(), "active install {n}");
        assert!(files.upgrade().is_none(), "source files {n}");
        assert!(tree.upgrade().is_none(), "advancement tree {n}");
        assert!(label.upgrade().is_none(), "derived advancement view {n}");
        assert!(set.upgrade().is_none(), "block sounds {n}");
        assert!(steps.upgrade().is_none(), "dispenser {n}");
        assert!(entry.upgrade().is_none(), "recipe entry {n}");
        assert!(recipe.upgrade().is_none(), "grouped recipe {n}");
        assert!(menu.upgrade().is_none(), "stonecutter menu {n}");
        assert!(loot.upgrade().is_none(), "loot registry {n}");
        assert!(inner.upgrade().is_none(), "nested loot table {n}");
    }
}

#[test]
fn every_install_retires_before_the_next_lookup_and_reset_restores_builtins() {
    let _guard = lock();
    verify_builtin();
    world(0).install();
    for i in 0..24 {
        let before = advancement::tree_key();
        let retired = probes(i);
        world(i + 1).install();
        retired();
        assert_ne!(before, advancement::tree_key());
    }
    let retired = probes(24);
    active::reset();
    retired();
    verify_builtin();
}

fn roll(table: &game_loot::Override) -> Vec<Stack> {
    game_loot::roll(table, &NoEnv, &mut game_loot::SplitMix(1), |_| {})
}

#[test]
fn a_world_switch_preserves_outstanding_readers_and_only_their_own_data() {
    let _guard = lock();
    let first = world(0);
    first.install();
    let retired = probes(0);
    let current = active::active().unwrap();
    let old = Arc::downgrade(&current);
    let files = Arc::downgrade(first.packs());
    let tree = weak(&advancement::all());
    let id = RecipeId::from_name("demo:craft").unwrap();
    let name = id.name();
    let recipe = id.recipe().unwrap();
    let label = title();
    let root = advancement::get(advancement::by_key("demo:root").unwrap());
    let sound = sound_sets::changed("stone").unwrap();
    let menu = stonecutting::menu(Block::DIRT.into());
    let steps = dispense_behavior::steps("default").unwrap();
    let table = game_loot::lookup("demo:outer").unwrap();

    std::thread::spawn(|| world(1).install()).join().unwrap();
    assert!(old.upgrade().is_some());
    assert!(current.tag("block", "climbable").unwrap().iter().any(|b| b == "stone"));
    drop(current);
    assert!(old.upgrade().is_none(), "a lookup result need not hold an entire world");
    assert!(files.upgrade().is_some(), "the first manager still owns its files");
    drop(first);
    assert!(files.upgrade().is_none());
    assert_eq!(name, "demo:craft");
    assert_eq!(recipe.group.as_deref(), Some("group_0"));
    assert_eq!(id.recipe().unwrap().group.as_deref(), Some("group_1"));
    assert_eq!(root.title, "Tree 0");
    assert_eq!(*title(), "Tree 1");
    drop(root);
    assert!(tree.upgrade().is_none(), "a retained layout need not retain the tree");
    assert_eq!(*label, "Tree 0");
    assert_eq!(sound.events[0].as_deref(), Some("demo:break_0"));
    assert_eq!(&*steps, &[dispense_behavior::Step::PlaceBlock]);
    assert_eq!(&*menu, &[(Item::DIAMOND, 1)]);
    assert_eq!(&*stonecutting::menu(Block::DIRT.into()), &[(Item::EMERALD, 1)]);
    assert_eq!(roll(&table), [Stack::new(Item::DIAMOND, 1)]);
    assert_eq!(roll(&game_loot::lookup("demo:outer").unwrap()), [Stack::new(Item::EMERALD, 1)]);
    drop((recipe, label, sound, menu, steps, table));
    retired();
}

#[test]
fn the_last_overlapping_reader_releases_a_reset_world() {
    let _guard = lock();
    world(8).install();
    let retired = probes(8);
    let old = Arc::downgrade(&active::active().unwrap());
    let (ready, waiting) = std::sync::mpsc::channel();
    let mut readers = Vec::new();
    for _ in 0..3 {
        let ready = ready.clone();
        let (resume, wait) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let snapshot = active::active().unwrap();
            let mut names = snapshot.tag_names("block");
            let tree = snapshot.advancements().unwrap();
            let root = tree.by_key("demo:root").unwrap();
            ready.send(()).unwrap();
            drop(ready);
            wait.recv().unwrap();
            assert!(active::active().is_none());
            assert!(names.any(|name| name == "climbable"));
            assert_eq!(tree[root.0 as usize].title, "Tree 8");
        });
        readers.push((resume, reader));
    }
    drop(ready);
    for _ in &readers {
        waiting.recv().unwrap();
    }
    active::reset();
    verify_builtin();
    for (resume, reader) in readers {
        assert!(old.upgrade().is_some());
        resume.send(()).unwrap();
        reader.join().unwrap();
    }
    retired();
}

#[test]
fn a_slow_derived_view_cannot_repopulate_the_replacement_tree() {
    let _guard = lock();
    world(2).install();
    let old = weak(&advancement::all());
    let before = advancement::per_tree(&TITLE, |tree| {
        std::thread::spawn(|| {
            world(3).install();
            assert_eq!(*title(), "Tree 3");
        })
        .join()
        .unwrap();
        tree.iter().find(|a| a.key == "demo:root").unwrap().title.clone()
    });
    assert_eq!(*before, "Tree 2");
    assert!(old.upgrade().is_none());
    assert_eq!(*title(), "Tree 3");
}

#[test]
fn lan_replacement_updates_sound_only_and_combined_installs_then_retires_them() {
    let _guard = lock();
    world(4).install();
    let (recipes, advancements) = active::lan_payload();
    let mut guest = Remote { sound_sets: sound_sets::lan_payload(), ..Remote::default() };
    guest.set_recipes(&recipes);
    guest.set_advancements(&advancements);
    guest.set_tags(&active::lan_tags_payload());
    active::reset();
    guest.install();
    verify_tags();
    assert_eq!(*title(), "Tree 4");
    let old = Arc::downgrade(&active::active().unwrap());
    let set = sound_sets::changed("stone").unwrap();
    let old_set = Arc::downgrade(&set);
    let recipe = RecipeId::from_name("demo:craft").unwrap().recipe().unwrap();
    let old_recipe = weak(&recipe);
    let menu = weak(&stonecutting::menu(Block::DIRT.into()));
    let label = weak(&title());
    let sound_only =
        Remote { sound_sets: serde_json::json!({"stone": {"break_sound":"demo:guest"}}), ..Remote::default() };
    sound_only.install();
    assert!(old.upgrade().is_none() && menu.upgrade().is_none() && label.upgrade().is_none());
    assert!(RecipeId::from_name("demo:craft").is_none());
    assert!(!Block::STONE.is_climbable());
    assert_eq!(recipe.group.as_deref(), Some("group_4"));
    assert_eq!(set.events[0].as_deref(), Some("demo:break_4"));
    drop((set, recipe));
    assert!(old_set.upgrade().is_none() && old_recipe.upgrade().is_none());
    let set = sound_sets::changed("stone").unwrap();
    assert_eq!(set.events[0].as_deref(), Some("demo:guest"));
    let last = Arc::downgrade(&set);
    drop(set);
    Remote::default().install();
    assert!(last.upgrade().is_none());
    verify_builtin();
}

#[test]
fn tag_only_reload_rebuilds_criteria_even_with_the_same_tree_and_progress() {
    let _guard = lock();
    let mut player = PlayerSession::new(PlayerId::HOST, DVec3::new(8.0, 145.0, 8.0));
    let world = World::new_remote(Arc::new(Generator::new(7)), 2);
    let entities = Entities::new(5);
    let mine = advancement::by_key("story/mine_stone").unwrap();
    let key = advancement::tree_key();
    let changed = |player: &mut PlayerSession, count| {
        player.inventory.slots[0] = Some(Stack::new(Item::STICK, count));
        player.tick_recipe_book(&world);
        player.tick_progress(&world, &entities);
    };
    changed(&mut player, 1);
    assert!(!player.advancements.is_done(mine));
    let dir = world_dir("ownership", "criteria");
    pack(&dir, "tags", &[("data/minecraft/tags/item/stone_tool_materials.json", r#"{"values":["minecraft:stick"]}"#)]);
    common::install(&dir);
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(key, advancement::tree_key());
    changed(&mut player, 2);
    assert!(player.advancements.is_done(mine));
    let old = Arc::downgrade(&active::active().unwrap());
    active::reset();
    assert!(old.upgrade().is_none(), "watch indices must not retain the rules");
    assert!(player.advancements.revoke(mine, "get_stone"));
    changed(&mut player, 3);
    assert!(!player.advancements.is_done(mine));
}

#[test]
fn first_trigger_after_reload_uses_the_replacement_watch_list() {
    let _guard = lock();
    let mut player = PlayerSession::new(PlayerId::HOST, DVec3::new(8.0, 145.0, 8.0));
    let world = World::new_remote(Arc::new(Generator::new(7)), 2);
    let entities = Entities::new(5);
    player.tick_progress(&world, &entities);
    assert!(!player.wants(Trigger::RecipeUnlocked));
    let dir = world_dir("ownership", "trigger");
    pack(
        &dir,
        "watch",
        &[
            (
                "data/demo/recipe/first.json",
                r#"{"type":"crafting_shapeless","ingredients":["minecraft:dirt"],"result":"minecraft:stick"}"#,
            ),
            (
                "data/demo/advancement/unlocked.json",
                r#"{"criteria":{"x":{"trigger":"minecraft:recipe_unlocked","conditions":{"recipe":"demo:first"}}}}"#,
            ),
        ],
    );
    common::install(&dir);
    std::fs::remove_dir_all(dir).unwrap();
    assert!(player.wants(Trigger::RecipeUnlocked));
    assert!(player.recipe_book.unlock(RecipeId::from_name("demo:first").unwrap()));
    player.tick_recipe_book(&world);
    player.tick_progress(&world, &entities);
    assert!(player.advancements.is_done(advancement::by_key("demo:unlocked").unwrap()));
}

#[test]
fn a_saved_furnace_owns_its_recipe_name_until_its_tally_is_gone() {
    for n in 0..32 {
        let saved = format!("-;-;-;0;0;0;200;1;0;1@demo@part_{n}:2:3");
        let furnace = Furnace::deserialize(&saved).unwrap();
        let cloned = furnace.clone();
        let name = Arc::downgrade(furnace.recipes_used[0].pack.as_ref().unwrap());
        drop(furnace);
        assert_eq!(cloned.serialize(), saved);
        drop(cloned);
        assert!(name.upgrade().is_none());
    }
}
