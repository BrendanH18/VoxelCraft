//! Brewing recipes share the pack generation used by the server, player
//! menus, hoppers and a LAN guest. The stand saves only its physical state.
mod common;

use common::{install, lock, pack, world_dir};
use glam::IVec3;
use voxelcraft::crafting::book::RecipeId;
use voxelcraft::datapack::{self, active};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::potion::Potion;
use voxelcraft::world::brewing::{BREW_TICKS, BrewingStand, brew_stack, fits_bottle_slot, is_ingredient};
use voxelcraft::world::container_sides::{Kind, can_place};

fn bottle(id: &str) -> Stack {
    Stack::new(Item::potion(Potion::from_id(id).unwrap()), 1)
}

const TONIC: &str = r##"{
    "type": "minecraft:brewing",
    "input": {"item": "minecraft:potion", "potion_contents": {"potions": "#demo:base"}},
    "reagent": {"item": "#demo:herbs"},
    "output": {"id":"minecraft:lingering_potion","components":{
        "minecraft:potion_contents":{"potion":"minecraft:healing"}
    }}
}"##;

#[test]
fn pack_brews_matching_bottles_once_and_survives_mid_brew_save_and_lan_install() {
    let _held = lock();
    let dir = world_dir("brew", "matching");
    let mut manager = install(&dir);
    pack(
        &dir,
        "tonic",
        &[
            ("data/demo/recipe/tonic.json", TONIC),
            ("data/demo/tags/potion/base.json", r##"{"values":["#minecraft:douses_fire","minecraft:awkward"]}"##),
            ("data/demo/tags/item/herbs.json", r#"{"values":["stick","feather"]}"#),
        ],
    );
    manager.reload_with(&["vanilla", "file/tonic"]).unwrap();
    assert!(RecipeId::from_name("demo:tonic").is_none());
    let product = Stack::lingering_potion(Potion::from_id("healing").unwrap());
    let mut stand = BrewingStand::default();
    assert!(stand.can_place(3, Item::STICK));
    assert!(can_place(Kind::BrewingStand, 3, Item::STICK, None, Some(IVec3::Y)));
    stand.bottles = [Some(bottle("water")), Some(bottle("mundane")), Some(bottle("awkward"))];
    stand.ingredient = Some(Stack::new(Item::STICK, 2));
    stand.fuel = Some(Stack::new(Item::BLAZE_POWDER, 1));
    assert!(!stand.step());
    assert_eq!(stand.brew_ticks, BREW_TICKS);
    assert_eq!(stand.tick(12.0), 0);
    let mut back = BrewingStand::deserialize(&stand.serialize()).unwrap();
    assert_eq!(back, stand);
    assert_eq!(back.tick(8.0), 1);
    assert_eq!(back.bottles, [Some(product), Some(bottle("mundane")), Some(product)]);
    assert_eq!(back.ingredient, Some(Stack::new(Item::STICK, 1)));
    assert_eq!(back.fuel_left, 19);
    let (recipes, _) = active::lan_payload();
    manager.reload_with(&["vanilla"]).unwrap();
    assert!(!is_ingredient(Item::STICK));
    let mut remote = active::Remote::default();
    remote.set_recipes(&recipes);
    remote.install();
    assert!(is_ingredient(Item::STICK));
    assert_eq!(brew_stack(bottle("water"), Item::STICK), Some(product));
    assert_eq!(brew_stack(bottle("awkward"), Item::FEATHER), Some(product));
    assert_eq!(brew_stack(bottle("mundane"), Item::FEATHER), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replacing_a_builtin_changes_only_that_recipe_and_a_failed_reload_keeps_it() {
    let _held = lock();
    let dir = world_dir("brew", "replacement");
    let mut manager = install(&dir);
    let path = "data/minecraft/recipe/brewing/potion_water_nether_wart.json";
    let replacement = r#"{"type":"brewing","input":{"item":"apple"},"reagent":{"item":"stick"},"output":"diamond"}"#;
    pack(
        &dir,
        "swap",
        &[
            (path, replacement),
            ("data/minecraft/tags/item/brewing_potion_inputs.json", r#"{"replace":true,"values":["stone"]}"#),
        ],
    );
    manager.reload_with(&["vanilla", "file/swap"]).unwrap();
    assert_eq!(brew_stack(bottle("water"), Item::NETHER_WART), None);
    let splash = Stack::new(Item::splash_potion(Potion::WATER), 1);
    assert!(brew_stack(splash, Item::NETHER_WART).is_some());
    assert!(fits_bottle_slot(Item::APPLE));
    assert!(fits_bottle_slot(bottle("water").item), "the property set is additive to the tag");
    assert!(!fits_bottle_slot(Item::GLASS_BOTTLE));
    assert!(can_place(Kind::BrewingStand, 0, Item::APPLE, None, Some(IVec3::X)));
    assert!(!can_place(Kind::BrewingStand, 0, Item::APPLE, Some(&splash), Some(IVec3::X)));
    let generation = datapack::generation();
    for bad in [
        TONIC,
        r#"{"type":"brewing","input":{"item":"apple"},"reagent":{"item":"stick"}}"#,
        r#"{"type":"brewing","input":{"item":"potion","potion_contents":{"potions":"missing"}},"reagent":{"item":"stick"},"output":"diamond"}"#,
        r#"{"type":"brewing","input":{"item":"potion"},"reagent":{"item":"stick"},"output":{"id":"potion","components":{"potion_contents":"bad"}}}"#,
    ] {
        pack(&dir, "swap", &[(path, bad)]);
        assert!(manager.reload_with(&["vanilla", "file/swap"]).is_err());
        assert_eq!(datapack::generation(), generation);
        assert_eq!(brew_stack(Stack::new(Item::APPLE, 1), Item::STICK), Some(Stack::new(Item::DIAMOND, 1)));
    }
    manager.reload_with(&["vanilla"]).unwrap();
    assert_eq!(brew_stack(bottle("water"), Item::NETHER_WART), Some(bottle("awkward")));
    assert!(!fits_bottle_slot(Item::APPLE));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn checked_recipe_uses_the_full_reagent_and_does_not_outlive_its_generation() {
    let _held = lock();
    let dir = world_dir("brew", "cache");
    let mut manager = install(&dir);
    let specific = r#"{"type":"brewing","input":{"item":"apple"},
        "reagent":{"item":"lingering_potion","potion_contents":{"potions":"healing"}},"output":"diamond"}"#;
    let broad = r#"{"type":"brewing","input":{"item":["apple","feather"]},
        "reagent":{"item":"lingering_potion","potion_contents":{"potions":"healing"}},"output":"gold_ingot"}"#;
    let files = [("data/zz/recipe/first.json", specific), ("data/aa/recipe/second.json", broad)];
    pack(&dir, "dual", &files);
    manager.reload_with(&["vanilla", "file/dual"]).unwrap();
    let mut stand = BrewingStand::default();
    stand.fuel_left = 3;
    stand.bottles[0] = Some(Stack::new(Item::FEATHER, 1));
    stand.ingredient = Some(Stack::lingering_potion(Potion::WATER));
    assert!(is_ingredient(Item::LINGERING_POTION));
    stand.step();
    assert!(!stand.is_brewing());
    let healing = Stack::lingering_potion(Potion::from_id("healing").unwrap());
    stand.ingredient = Some(healing);
    stand.step();
    stand.bottles[0] = Some(Stack::new(Item::APPLE, 1));
    assert_eq!(stand.tick(20.0), 1);
    assert_eq!(stand.bottles[0], Some(Stack::new(Item::GOLD_INGOT, 1)), "last recipe still matches");
    manager.reload_with(&["vanilla", "file/dual"]).unwrap();
    stand.bottles[0] = Some(Stack::new(Item::APPLE, 1));
    stand.ingredient = Some(healing);
    stand.step();
    assert_eq!(stand.tick(20.0), 1);
    assert_eq!(stand.bottles[0], Some(Stack::new(Item::DIAMOND, 1)), "fresh lookup sorts path before namespace");
    let _ = std::fs::remove_dir_all(dir);
}
