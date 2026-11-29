//! Every Java 26.3 recipe (crafting, cooking, stonecutting, smithing) against
//! VoxelCraft's recipe data, both ways. Reference recipes whose items aren't
//! registered are listed, not failed; intentional differences are in the
//! allow-lists in `java_recipes/compare.rs`. `examples/recipe_audit.rs`
//! prints the same report as JSON.

#[path = "java_recipes/compare.rs"]
mod compare;

use compare::{Reference, Section};

fn check(name: &str, s: &Section, at_least: usize) {
    eprintln!(
        "{name}: compared {}, matched {}, allow-listed {}, unregistered {}",
        s.compared,
        s.matched,
        s.allowed.len(),
        s.unregistered.len()
    );
    assert!(s.compared >= at_least, "{name}: only {} reference recipes compared", s.compared);
    assert!(s.special.is_empty(), "{name}: reference recipes needing an allow-list decision: {:#?}", s.special);
    assert!(s.failures.is_empty(), "{name}: {} mismatches:\n{}", s.failures.len(), s.failures.join("\n"));
}

#[test]
fn names_resolve_to_distinct_items() {
    let r = Reference::load();
    let collisions = r.names.collisions();
    assert!(collisions.is_empty(), "Java names sharing one VoxelCraft item: {collisions:#?}");
}

#[test]
fn crafting_recipes_match_java() {
    check("crafting", &compare::compare_crafting(&Reference::load()), 700);
}

#[test]
fn cooking_recipes_match_java() {
    check("cooking", &compare::compare_cooking(&Reference::load()), 90);
}

#[test]
fn stonecutting_recipes_match_java() {
    check("stonecutting", &compare::compare_stonecutting(&Reference::load()), 200);
}

#[test]
fn smithing_recipes_match_java() {
    check("smithing", &compare::compare_smithing(&Reference::load()), 9 + 18);
}

/// v1.0 second gap round R5: `Item.getCraftingRemainder` for every item
/// both games register, against the five items Java 26.3's `Items` gives a
/// `craftRemainder` (`craft_remainders.json`), and every grid that uses
/// one leaves it in the ingredient's slot.
#[test]
fn crafting_remainders_match_java() {
    use voxelcraft::{crafting::Grid, inventory::Stack, item::Item};
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/java/26.3/craft_remainders.json")).unwrap();
    let java = fixture["remainders"].as_object().unwrap();
    let names = compare::Names::load();
    let mut checked = 0;
    for item in Item::all_items() {
        let name = names.name(item);
        if name.starts_with('<') {
            continue;
        }
        let want = java.get(&name).map(|v| names.item(v.as_str().unwrap()).expect("remainder registered"));
        assert_eq!(item.crafting_remainder(), want, "{name}");
        checked += 1;
    }
    assert!(checked > 1000, "only {checked} items compared");
    for name in java.keys() {
        assert!(names.item(name).is_some(), "{name} is registered");
    }
    // The cake's milk buckets stay in the grid as buckets.
    let mut g = Grid::new(3);
    for (i, item) in [
        Item::MILK_BUCKET,
        Item::MILK_BUCKET,
        Item::MILK_BUCKET,
        Item::SUGAR,
        Item::EGG,
        Item::SUGAR,
        Item::WHEAT,
        Item::WHEAT,
        Item::WHEAT,
    ]
    .into_iter()
    .enumerate()
    {
        g.cells[i] = Some(Stack::new(item, 1));
    }
    assert_eq!(g.result().map(|s| s.item), Some(Item::CAKE));
    assert!(g.consume_with_remainders().is_empty());
    assert_eq!(&g.cells[..3], &[Some(Stack::new(Item::BUCKET, 1)); 3]);
    assert!(g.cells[3..].iter().all(Option::is_none));
}
