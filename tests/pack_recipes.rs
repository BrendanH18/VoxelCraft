//! v1.7 Track 1: data pack recipes in the recipe book (listing, unlocking,
//! toasts, saving), the recipe types packs add (transmute, dye, imbue,
//! campfire, smithing transform and trim), cooking time, experience and
//! result components, advancement rewards (`recipes`, `loot`, `function`)
//! and the LAN copy a guest builds. See
//! `docs/verification/2026-12-07-v1.7-track-1-pack-recipes-rewards.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
mod common;

use common::{install, lock, pack, world_dir};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::advancement;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::function::{FunctionLibrary, Functions};
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::crafting::Grid;
use voxelcraft::crafting::book::{self, RecipeBook, RecipeId, java_item};
use voxelcraft::datapack::{self, PackManager};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::components::{Trim, TrimMaterial, TrimPattern, dyed_color};
use voxelcraft::inventory::{Inventory, Stack};
use voxelcraft::item::Item;
use voxelcraft::loot_data::Registries;
use voxelcraft::potion::Potion;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::furnace::{Furnace, FurnaceKind};
use voxelcraft::world::terrain::{Dimension, Generator};

fn item(id: &str) -> Item {
    java_item(id).unwrap_or_else(|| panic!("{id}"))
}

fn grid(cells: &[(usize, Stack)]) -> Grid {
    let mut g = Grid::new(3);
    for &(i, s) in cells {
        g.cells[i] = Some(s);
    }
    g
}

fn one(id: &str) -> Stack {
    Stack::new(item(id), 1)
}

#[test]
fn smithing_commands_and_screens_reserve_every_pack_ingredient_before_awarding_the_recipe() {
    use voxelcraft::agent::{Agent, Command};
    use voxelcraft::session::workstations::{Take, Workstation};
    let _held = lock();
    let dir = world_dir("pack-recipes", "smithing-transactions");
    pack(
        &dir,
        "p",
        &[
            (
                "data/demo/recipe/double.json",
                r#"{"type":"smithing_transform","template":"minecraft:dirt",
         "base":"minecraft:stick","addition":"minecraft:dirt","result":{"id":"minecraft:emerald","count":3}}"#,
            ),
            (
                "data/demo/recipe/free_template.json",
                r#"{"type":"smithing_transform","base":"minecraft:iron_sword",
         "addition":"minecraft:dirt","result":"minecraft:golden_sword"}"#,
            ),
            (
                "data/demo/recipe/free_addition.json",
                r#"{"type":"smithing_transform","base":"minecraft:paper",
         "template":"minecraft:stick","result":"minecraft:book"}"#,
            ),
        ],
    );
    install(&dir);
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let pos = IVec3::new(11, 151, 8);
    w.set_block(pos, Block::SMITHING_TABLE);
    let mut e = Entities::new(7);
    let mut a = Agent::new(FEET);
    let recipe = RecipeId::from_name("demo:double").unwrap();
    a.inventory.slots[0] = Some(one("stick"));
    a.inventory.slots[1] = Some(one("dirt"));
    let before = a.inventory.clone();
    assert!(a.execute(Command::Smithing, &mut w, &mut e, &[]).is_err());
    assert_eq!(a.inventory, before, "one dirt can't pay both costs");
    assert!(!a.recipe_book.knows(recipe));

    // A partially fitting result must not spend anything or spill a
    // remainder. Once there is space, two dirt from one slot pay both costs.
    a.inventory.slots.fill(Some(Stack::new(Block::STONE, 64)));
    a.inventory.slots[0] = Some(Stack::new(Item::STICK, 2));
    a.inventory.slots[1] = Some(Stack::new(Block::DIRT, 3));
    a.inventory.slots[2] = Some(Stack::new(Item::EMERALD, 62));
    let before = a.inventory.clone();
    assert!(a.execute(Command::Smithing, &mut w, &mut e, &[]).is_err());
    assert_eq!(a.inventory, before);
    assert!(!a.recipe_book.knows(recipe));
    assert!(e.items.is_empty());
    a.inventory.slots[2] = Some(Stack::new(Item::EMERALD, 61));
    a.execute(Command::Smithing, &mut w, &mut e, &[]).unwrap();
    assert_eq!(a.inventory.get(0), Some(one("stick")));
    assert_eq!(a.inventory.get(1), Some(one("dirt")));
    assert_eq!(a.inventory.get(2), Some(Stack::new(Item::EMERALD, 64)));
    assert!(a.recipe_book.knows(recipe));

    let mut s = PlayerSession::new(PlayerId(8), FEET);
    s.work = [Some(one("dirt")), Some(one("stick")), Some(one("dirt"))];
    let preview = s.smithing_preview().unwrap();
    assert_eq!(preview, Stack::new(Item::EMERALD, 3));
    s.inventory = before;
    let inputs = s.work;
    let station = Workstation::Smithing(pos);
    assert!(s.take_work_result(station, Take::QuickMove, &mut w, &mut e).is_err());
    assert_eq!(s.work, inputs);
    assert_eq!(s.inventory.get(2), Some(Stack::new(Item::EMERALD, 62)));
    assert!(!s.recipe_book.knows(recipe));
    s.take_work_result(station, Take::Cursor, &mut w, &mut e).unwrap();
    assert_eq!(s.inventory.cursor, Some(preview));
    assert!(s.recipe_book.knows(recipe));

    // Three affordable takes, room for two. The last must leave all
    // three inputs intact, including both copies of the dirt.
    s.work = inputs.map(|slot| slot.map(|s| Stack { count: 3, ..s }));
    s.inventory.slots[2] = Some(Stack::new(Item::EMERALD, 57));
    s.take_work_result(station, Take::QuickMove, &mut w, &mut e).unwrap();
    assert_eq!(s.work, inputs);
    assert_eq!(s.inventory.get(2), Some(Stack::new(Item::EMERALD, 63)));
    assert_eq!(s.inventory.cursor, Some(preview));
    assert_eq!(s.smithing_preview(), Some(preview));
    s.work[2] = None;
    assert!(s.take_work_result(station, Take::Cursor, &mut w, &mut e).is_err());
    assert_eq!(s.inventory.cursor, Some(preview));
    assert_eq!(s.work, [inputs[0], inputs[1], None]);

    for (base, other, result, name) in
        [("iron_sword", "dirt", "golden_sword", "demo:free_template"), ("paper", "stick", "book", "demo:free_addition")]
    {
        let mut a = Agent::new(FEET);
        a.inventory.slots[0] = Some(one(base));
        a.inventory.slots[8] = Some(one(other));
        a.execute(Command::Smithing, &mut w, &mut e, &[]).unwrap();
        assert_eq!(a.inventory.get(0), Some(one(result)));
        assert_eq!(a.inventory.get(8), None);
        assert!(a.recipe_book.knows(RecipeId::from_name(name).unwrap()));
    }
    datapack::active::reset();
    std::fs::remove_dir_all(dir).unwrap();
}

/// The recipe types v1.7 adds, from `TransmuteRecipe`, `DyeRecipe`,
/// `ImbueRecipe`, `SmithingTransformRecipe` and `SmithingTrimRecipe`.
#[test]
fn transmute_dye_imbue_and_smithing_recipes_from_a_pack() {
    let _held = lock();
    let world = world_dir("pack-recipes", "types");
    pack(
        &world,
        "p",
        &[
            // Keeps the input's damage; one or two diamonds.
            (
                "data/demo/recipe/upgrade.json",
                r#"{"type":"crafting_transmute","input":"minecraft:iron_sword","material":"minecraft:diamond",
                   "material_count":{"min":1,"max":2},"result":"minecraft:diamond_sword"}"#,
            ),
            // No id: the input's item, one more per material.
            (
                "data/demo/recipe/more_sticks.json",
                r#"{"type":"minecraft:crafting_transmute","input":"minecraft:stick","material":"minecraft:dirt",
                   "material_count":{"max":8},"add_material_count_to_result":true,"result":{}}"#,
            ),
            (
                "data/demo/recipe/dyed_helmet.json",
                r##"{"type":"crafting_dye","target":"minecraft:leather_boots","dye":["minecraft:red_dye","minecraft:dirt"],
                    "result":{"id":"minecraft:leather_helmet"}}"##,
            ),
            (
                "data/demo/recipe/potion_arrows.json",
                r#"{"type":"crafting_imbue","source":"minecraft:potion","material":"minecraft:arrow",
                   "result":{"id":"minecraft:tipped_arrow","count":8}}"#,
            ),
            // No template: an empty template slot.
            (
                "data/demo/recipe/gild.json",
                r#"{"type":"smithing_transform","base":"minecraft:iron_sword","addition":"minecraft:dirt",
                   "result":{"id":"minecraft:golden_sword","components":{"minecraft:custom_name":"Gilded"}}}"#,
            ),
            (
                "data/demo/recipe/dirt_trim.json",
                r#"{"type":"smithing_trim","template":"minecraft:dirt","base":"minecraft:iron_chestplate",
                   "addition":"minecraft:emerald","pattern":"minecraft:coast"}"#,
            ),
            // Java's errors: out of bounds, not a trim pattern.
            (
                "data/demo/recipe/too_many.json",
                r#"{"type":"crafting_transmute","input":"minecraft:stick","material":"minecraft:dirt","material_count":9,"result":"minecraft:diamond"}"#,
            ),
            (
                "data/demo/recipe/bad_trim.json",
                r#"{"type":"smithing_trim","template":"minecraft:dirt","base":"minecraft:iron_chestplate","addition":"minecraft:emerald","pattern":"demo:nope"}"#,
            ),
        ],
    );
    let worn = Stack { damage: 7, ..one("iron_sword") };
    let upgrade = grid(&[(0, worn), (4, one("diamond"))]);
    assert_eq!(upgrade.result(), None, "not before the pack");
    install(&world);
    let a = datapack::active::active().unwrap();
    assert!(a.recipes.entry_named("demo:too_many").is_none());
    assert!(a.recipes.entry_named("demo:bad_trim").is_none());

    // Transmute.
    assert_eq!(upgrade.result(), Some(Stack { item: item("diamond_sword"), ..worn }));
    let two = grid(&[(0, worn), (4, one("diamond")), (8, one("diamond"))]);
    assert_eq!(two.result().map(|s| s.item), Some(item("diamond_sword")));
    let three = grid(&[(0, worn), (3, one("diamond")), (4, one("diamond")), (8, one("diamond"))]);
    assert_eq!(three.result(), None, "over material_count's max");
    assert_eq!(grid(&[(0, worn)]).result(), None, "under its min");
    let sticks = grid(&[(0, one("stick")), (1, one("dirt")), (2, one("dirt")), (5, one("dirt"))]);
    assert_eq!(sticks.result(), Some(Stack::new(Item::STICK, 4)));

    // Dye: the target and at least one dye; the result takes the colour.
    let boots = grid(&[(0, one("leather_boots")), (1, one("red_dye"))]);
    let helmet = boots.result().expect("dyed");
    assert_eq!(helmet.item, item("leather_helmet"));
    assert!(dyed_color(&helmet).is_some());
    // Dirt is in the ingredient but isn't a dye.
    assert_eq!(grid(&[(0, one("leather_boots")), (1, one("dirt"))]).result(), None);
    assert_eq!(grid(&[(0, one("leather_boots"))]).result(), None);

    // Imbue: the potion in the middle of eight arrows; any potion.
    let swiftness = Potion::from_id("swiftness").unwrap();
    let mut cells: Vec<(usize, Stack)> = (0..9).filter(|&i| i != 4).map(|i| (i, one("arrow"))).collect();
    cells.push((4, Stack::new(Item::potion(swiftness), 1)));
    let arrows = grid(&cells).result().expect("imbued");
    assert_eq!(arrows.item, Item::TIPPED_ARROW);
    assert_eq!(arrows.count, 8);
    assert_eq!(arrows.arrow_potion(), Some(swiftness));
    cells.pop();
    assert_eq!(grid(&cells).result(), None, "the middle is empty");

    // Smithing transform without a template.
    use voxelcraft::smithing;
    assert!(smithing::is_addition(item("dirt")) && smithing::is_template(item("dirt")));
    let (gilded, id) = smithing::result(None, Some(worn), Some(one("dirt"))).expect("gilded");
    assert_eq!(id.as_deref(), Some("demo:gild"));
    assert_eq!((gilded.item, gilded.damage, gilded.display_name()), (item("golden_sword"), 7, "Gilded"));
    assert!(smithing::result(Some(one("dirt")), Some(worn), Some(one("dirt"))).is_none(), "a template it lacks");
    // Smithing trim.
    let (trimmed, id) =
        smithing::result(Some(one("dirt")), Some(one("iron_chestplate")), Some(one("emerald"))).expect("trimmed");
    assert_eq!(id.as_deref(), Some("demo:dirt_trim"));
    assert_eq!(trimmed.trim, Some(Trim { pattern: TrimPattern::Coast, material: TrimMaterial::Emerald }));
    assert!(
        smithing::result(Some(one("dirt")), Some(trimmed), Some(one("emerald"))).is_none(),
        "the same trim again makes nothing"
    );
    // The built-in netherite upgrade still works.
    let template = one("netherite_upgrade_smithing_template");
    let up = smithing::result(Some(template), Some(one("diamond_sword")), Some(one("netherite_ingot")));
    assert_eq!(up.map(|(s, id)| (s.item, id)), Some((item("netherite_sword"), None)));

    datapack::active::reset();
    assert_eq!(upgrade.result(), None);
    assert!(!smithing::is_template(item("dirt")));
    let _ = std::fs::remove_dir_all(&world);
}

/// `AbstractCookingRecipe`'s `cookingtime` and `experience`, the result's
/// count and components, and the campfire's `CookingTotalTimes`.
#[test]
fn cooking_time_experience_components_and_the_campfire() {
    let _held = lock();
    let world = world_dir("pack-recipes", "cooking");
    pack(
        &world,
        "p",
        &[
            (
                "data/demo/recipe/dirt.json",
                r#"{"type":"smelting","ingredient":"minecraft:dirt","cookingtime":50,"experience":1.5,
                   "result":{"id":"minecraft:diamond","count":2,"components":{"minecraft:custom_name":"Shiny"}}}"#,
            ),
            (
                "data/demo/recipe/campfire_dirt.json",
                r#"{"type":"campfire_cooking","ingredient":"minecraft:dirt","cookingtime":40,"result":"minecraft:emerald"}"#,
            ),
            // `cookingtime` is required.
            (
                "data/demo/recipe/untimed.json",
                r#"{"type":"blasting","ingredient":"minecraft:dirt","result":"minecraft:stick"}"#,
            ),
        ],
    );
    install(&world);
    let a = datapack::active::active().unwrap();
    assert!(a.recipes.entry_named("demo:untimed").is_none());
    assert_eq!(FurnaceKind::Blast.recipe(item("dirt")), None);
    let r = FurnaceKind::Normal.recipe(item("dirt")).expect("pack recipe");
    assert_eq!((r.result.item, r.result.count, r.result.display_name()), (Item::DIAMOND, 2, "Shiny"));
    assert_eq!((r.time, r.xp), (50, 1.5));
    // The built-in recipes keep Java's 200 ticks.
    assert_eq!(FurnaceKind::Normal.recipe(item("raw_iron")).map(|r| r.time), Some(200));

    // A furnace cooks in 50 ticks and adds two at a time; the time survives
    // a save.
    let mut f = Furnace {
        input: Some(Stack::new(item("dirt"), 3)),
        fuel: Some(Stack::new(item("coal"), 1)),
        ..Furnace::default()
    };
    for _ in 0..50 {
        f.step();
    }
    assert_eq!(f.output.map(|s| (s.item, s.count)), Some((Item::DIAMOND, 2)));
    assert_eq!(f.cook_total, 50);
    for _ in 0..20 {
        f.step();
    }
    let back = Furnace::deserialize(&f.serialize()).expect("saved");
    assert_eq!((back.cook, back.cook_total), (f.cook, 50));
    // A full output stops it (`canBurn`).
    let mut full = Furnace {
        input: Some(Stack::new(item("dirt"), 1)),
        fuel: Some(Stack::new(item("coal"), 1)),
        output: Some(Stack { count: 63, ..r.result }),
        ..Furnace::default()
    };
    for _ in 0..60 {
        full.step();
    }
    assert_eq!(full.output.map(|s| s.count), Some(63));

    // The campfire: 40 ticks, saved per slot.
    use voxelcraft::world::utilities::campfire;
    assert_eq!(campfire::recipe(item("dirt")), Some((Stack::new(Item::EMERALD, 1), 40)));
    assert_eq!(campfire::recipe(item("beef")).map(|(s, t)| (s.item, t)), Some((item("cooked_beef"), 600)));

    datapack::active::reset();
    assert_eq!(campfire::recipe(item("dirt")), None);
    assert_eq!(FurnaceKind::Normal.recipe(item("dirt")), None);
    let _ = std::fs::remove_dir_all(&world);
}

fn empty_sky() -> rustc_hash::FxHashMap<IVec3, Arc<ChunkData>> {
    let mut saved = rustc_hash::FxHashMap::default();
    for y in 0..8 {
        saved.insert(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    }
    saved
}

/// `ServerRecipeBook`: pack recipes list, unlock (by their advancement
/// and by `/recipe`), toast unless `show_notification` is false, save by
/// name and are dropped on load once the pack is gone.
#[test]
fn pack_recipes_in_the_book_unlock_toast_and_save() {
    let _held = lock();
    let world = world_dir("pack-recipes", "book");
    // Replacing a built-in recipe's advancement replaces its unlock rule.
    let planks = RecipeId::from_name("oak_planks").unwrap();
    let planks_advancement = format!("data/minecraft/advancement/recipes/{}.json", planks.raw().unlock.advancement);
    pack(
        &world,
        "p",
        &[
            (
                "data/demo/recipe/gem_block.json",
                r###"{"type":"crafting_shaped","category":"building","group":"gems","pattern":["##","##"],
                   "key":{"#":"minecraft:emerald"},"result":{"id":"minecraft:emerald_block"}}"###,
            ),
            (
                "data/demo/recipe/quiet.json",
                r#"{"type":"crafting_shapeless","show_notification":false,"ingredients":["minecraft:dirt","minecraft:stick"],"result":"minecraft:diamond"}"#,
            ),
            // Java's recipe advancement shape: the recipes reward.
            (
                "data/demo/advancement/recipes/building_blocks/gem_block.json",
                r#"{"parent":"minecraft:recipes/root","criteria":{"has_emerald":{"trigger":"minecraft:inventory_changed",
                   "conditions":{"items":[{"items":"minecraft:emerald"}]}},"has_the_recipe":{"trigger":"minecraft:recipe_unlocked",
                   "conditions":{"recipe":"demo:gem_block"}}},"requirements":[["has_emerald","has_the_recipe"]],
                   "rewards":{"recipes":["demo:gem_block"]}}"#,
            ),
            (
                planks_advancement.as_str(),
                r#"{"parent":"minecraft:recipes/root","criteria":{"never":{"trigger":"minecraft:impossible"}},"rewards":{"recipes":["minecraft:oak_planks"]}}"#,
            ),
        ],
    );
    let builtin = RecipeId::count();
    install(&world);
    assert_eq!(RecipeId::count(), builtin + 2);
    let gem = RecipeId::from_name("demo:gem_block").expect("listed");
    let quiet = RecipeId::from_name("demo:quiet").unwrap();
    assert!(!gem.is_builtin());
    assert_eq!((gem.name().as_ref(), gem.full_name()), ("demo:gem_block", "demo:gem_block".to_string()));
    let shown = gem.recipe().expect("in the book");
    assert_eq!(shown.group.as_deref(), Some("gems"));
    assert_eq!(shown.result.item, item("emerald_block"));
    let emeralds = grid(&[(0, one("emerald")), (1, one("emerald")), (3, one("emerald")), (4, one("emerald"))]);
    assert_eq!(book::grid_recipe(&emeralds), Some(gem));

    // The advancement tree has it, under the synthetic `recipes/root`.
    let adv = advancement::by_key("demo:recipes/building_blocks/gem_block").expect("loaded");
    assert_eq!(advancement::get(adv).rewards.recipes, ["demo:gem_block"]);
    assert!(advancement::by_key("minecraft:recipes/root").is_some());

    // Granting it hands over its recipes (`AdvancementRewards.grant`).
    let mut s = PlayerSession::new(PlayerId::HOST, FEET);
    assert!(s.advancements.grant(adv, "has_emerald", 1));
    s.reward_advancements();
    assert!(s.recipe_book.knows(gem));
    assert!(s.advancements.take_deferred().is_empty(), "nothing for the server");
    assert_eq!(s.recipe_book.take_unlocked(), [gem]);
    assert_eq!(s.recipe_book.take_toasts(), [gem]);
    assert_eq!(gem.toast().map(|(_, r)| r.item), Some(item("emerald_block")));
    // `show_notification: false` learns it with no toast.
    assert!(s.recipe_book.unlock(quiet));
    assert!(s.recipe_book.take_toasts().is_empty());
    // The book lists it.
    assert!(book::collections(&s.recipe_book).iter().any(|c| c.recipes.contains(&gem)));

    // The replaced built-in advancement no longer unlocks oak planks.
    let mut inv = Inventory::default();
    inv.add_stack(Stack::new(item("oak_log"), 1));
    let mut fresh = RecipeBook::default();
    fresh.tick(&inv, false);
    assert!(!fresh.knows(planks));

    // Saved by name; reloaded while the pack is there.
    let saved = s.recipe_book.serialize();
    assert!(saved.contains("demo:gem_block") && saved.contains("demo:quiet"), "{saved}");
    let back = RecipeBook::deserialize(&saved);
    assert!(back.knows(gem) && back.knows(quiet));
    assert_eq!(back.known_count(), s.recipe_book.known_count());
    assert_eq!(back.serialize(), saved);

    // `/recipe take` and `/recipe give` by the pack id.
    let mut g = Game::new(None);
    g.host.recipe_book = back;
    assert_eq!(g.ok("recipe take @s demo:gem_block"), "Took 1 recipe(s) from Ada");
    assert!(!g.host.recipe_book.knows(gem));
    assert_eq!(g.ok("recipe give @s demo:gem_block"), "Unlocked 1 recipe(s) for Ada");
    assert!(g.host.recipe_book.knows(gem));

    // Without the pack its recipes are dropped on load, as Java's are.
    datapack::active::reset();
    assert_eq!(RecipeId::count(), builtin);
    let gone = RecipeBook::deserialize(&saved);
    assert!(!gone.serialize().contains("demo:"));
    let mut fresh = RecipeBook::default();
    fresh.tick(&inv, false);
    assert!(fresh.knows(planks), "the built-in rule is back");
    let _ = std::fs::remove_dir_all(&world);
}

/// `AdvancementRewards.grant`'s loot and function: the loot goes to the
/// inventory (the rest dropped at the player) and the function runs as the
/// player.
#[test]
fn loot_and_function_rewards_run_through_the_server() {
    let _held = lock();
    let world = world_dir("pack-recipes", "rewards");
    pack(
        &world,
        "p",
        &[
            (
                "data/demo/advancement/prize.json",
                r#"{"criteria":{"tick":{"trigger":"minecraft:tick"}},"rewards":{"loot":["demo:prize"],"function":"demo:thanks","experience":5}}"#,
            ),
            (
                "data/demo/loot_table/prize.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#,
            ),
            ("data/demo/function/thanks.mcfunction", "give @s minecraft:emerald 2\n"),
            // A reward naming a missing table is a load error in Java; this
            // one names a bad id.
            (
                "data/demo/advancement/broken.json",
                r#"{"criteria":{"tick":{"trigger":"minecraft:tick"}},"rewards":{"loot":"Not An Id"}}"#,
            ),
        ],
    );
    let manager = install(&world);
    assert!(advancement::by_key("demo:broken").is_none(), "its rewards don't read");
    let prize = advancement::by_key("demo:prize").unwrap();
    let rewards = advancement::get(prize).rewards.clone();
    assert!(rewards.needs_server());
    let mut g = Game::new(Some(manager));
    // What the game builds from its packs (`apply_data_pack_reload`).
    let packs = g.packs.as_ref().unwrap().packs().clone();
    g.functions = Functions::new(FunctionLibrary::from_packs(&packs), Default::default());
    g.registries = Registries::from_packs(&packs);
    assert!(g.host.advancements.grant(prize, "tick", 1));
    g.host.reward_advancements();
    assert_eq!(g.host.vitals.xp.total, 5);
    assert_eq!(g.host.advancements.take_deferred(), [prize]);
    assert!(g.registries.loot_tables.contains_key("demo:prize"), "{:?}", g.registries.errors);
    g.rewards(&rewards);
    assert_eq!(count(&g.host.inventory, Item::DIAMOND), 3);
    assert_eq!(count(&g.host.inventory, Item::EMERALD), 2);
    // A full inventory drops the loot at the player (and `give` drops the
    // function's emeralds).
    for s in &mut g.host.inventory.slots {
        *s = Some(Stack::new(item("dirt"), 64));
    }
    g.rewards(&rewards);
    let dropped: Vec<(Item, u8)> = g.entities.items.iter().map(|e| (e.stack.item, e.stack.count)).collect();
    assert!(dropped.contains(&(Item::DIAMOND, 3)), "{dropped:?}");
    assert_eq!(dropped.iter().map(|d| u32::from(d.1)).sum::<u32>(), 5, "{dropped:?}");
    datapack::active::reset();
    let _ = std::fs::remove_dir_all(&world);
}

fn count(inv: &Inventory, it: Item) -> u32 {
    inv.slots.iter().flatten().filter(|s| s.item == it).map(|s| u32::from(s.count)).sum()
}

/// A LAN guest builds the host's pack recipes and advancements from
/// [`datapack::active::lan_payload`] (packets 15 and 16).
#[test]
fn a_lan_guest_builds_the_hosts_pack_recipes_and_advancements() {
    let _held = lock();
    let world = world_dir("pack-recipes", "lan");
    pack(
        &world,
        "p",
        &[
            (
                "data/demo/recipe/gem_block.json",
                r##"{"type":"crafting_shapeless","ingredients":["#minecraft:planks","minecraft:emerald"],"result":"minecraft:emerald_block"}"##,
            ),
            (
                "data/minecraft/recipe/stick.json",
                r#"{"type":"crafting_shapeless","ingredients":["minecraft:dirt"],"result":"minecraft:stick"}"#,
            ),
            (
                "data/demo/advancement/recipes/misc/gem_block.json",
                r#"{"parent":"minecraft:recipes/root","criteria":{"x":{"trigger":"minecraft:tick"}},"rewards":{"recipes":["demo:gem_block"]}}"#,
            ),
            (
                "data/demo/advancement/root.json",
                r#"{"criteria":{"x":{"trigger":"minecraft:tick"}},"display":{"icon":{"id":"minecraft:emerald"},"title":"Demo","description":"d"}}"#,
            ),
        ],
    );
    install(&world);
    let host_count = RecipeId::count();
    let host_advancements = advancement::all().len();
    let (recipes, advancements) = datapack::active::lan_payload();
    // Over the wire as text.
    let recipes: serde_json::Value = serde_json::from_str(&recipes.to_string()).unwrap();
    let advancements: serde_json::Value = serde_json::from_str(&advancements.to_string()).unwrap();
    datapack::active::reset();
    assert!(RecipeId::from_name("demo:gem_block").is_none());

    let mut remote = datapack::active::Remote::default();
    remote.set_recipes(&recipes);
    remote.set_advancements(&advancements);
    remote.install();
    assert_eq!(RecipeId::count(), host_count);
    let gem = RecipeId::from_name("demo:gem_block").expect("the guest's book lists it");
    let g = grid(&[(0, one("oak_planks")), (1, one("emerald"))]);
    assert_eq!(g.result(), Some(one("emerald_block")));
    assert_eq!(book::grid_recipe(&g), Some(gem));
    assert_eq!(grid(&[(0, one("dirt"))]).result(), Some(one("stick")));
    // The book shows the replacing recipe under the built-in id.
    let stick = RecipeId::from_name("stick").unwrap();
    assert!(stick.replaced());
    assert_eq!(stick.recipe().map(|r| r.ingredients.clone()), Some(vec![vec![item("dirt")]]));
    assert_eq!(advancement::all().len(), host_advancements);
    assert!(advancement::by_key("demo:root").is_some());
    assert!(advancement::by_key("demo:recipes/misc/gem_block").is_some());
    // A book the guest saved with the pack's names reads back.
    let mut b = RecipeBook::default();
    b.unlock(gem);
    assert!(RecipeBook::deserialize(&b.serialize()).knows(gem));
    datapack::active::reset();
    let _ = std::fs::remove_dir_all(&world);
}

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host in an empty sky, with the world's packs.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    host: PlayerSession,
    packs: Option<PackManager>,
    functions: Functions,
    registries: Registries,
}

impl Game {
    fn new(packs: Option<PackManager>) -> Self {
        let world = World::new_headless(Arc::new(Generator::new(1)), empty_sky(), 2);
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            host: PlayerSession::new(PlayerId::HOST, FEET),
            packs,
            functions: Functions::default(),
            registries: Registries::default(),
        }
    }

    fn with_server<T>(&mut self, f: impl FnOnce(&mut Server) -> T) -> T {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host }];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.packs = self.packs.as_mut();
        server.functions = Some(&mut self.functions);
        server.loot.registries = Some(&self.registries);
        f(&mut server)
    }

    fn reply(&mut self, line: &str) -> Reply {
        self.with_server(|s| s.run(0, PermissionLevel::Owners, line))
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.reply(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    fn rewards(&mut self, rewards: &advancement::Rewards) {
        self.with_server(|s| s.advancement_rewards(0, rewards));
    }
}
