//! Brewing is a special recipe in 26.4. A stand tests both actual
//! stacks, but its slots and hoppers accept items by recipe property set
//! without testing the potion contents. No brewing recipe goes in the book.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde_json::Value;

use super::{PackRecipe, Shape, ingredient};
use crate::datapack::bare;
use crate::inventory::Stack;
use crate::item::Item;
use crate::loot_data::Ids;
use crate::loot_data::component_preds::More;
use crate::potion::Potion;
use crate::world::brewing::builtin_stack;

type Tags = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, PartialEq)]
struct Input {
    items: Vec<Item>,
    contents: Option<More>,
}

impl Input {
    fn parse(v: &Value, items: &Tags, potions: &Tags) -> Result<Self, String> {
        let items = ingredient(&v["item"], items)?;
        let mut contents = v
            .get("potion_contents")
            .map(|value| More::parse("potion_contents", value).expect("known potion predicate"))
            .transpose()?;
        if let Some(More::Potions(Some(ids), _)) = &mut contents {
            if let Ids::Tag(tag) = ids {
                let names = potions.get(bare(tag)).ok_or_else(|| format!("Unknown potion tag: #{tag}"))?;
                *ids = Ids::List(names.iter().map(|id| crate::loot_data::full_id(id)).collect());
            }
            if let Ids::List(names) = ids
                && let Some(bad) = names.iter().find(|id| Potion::from_id(id).is_none())
            {
                return Err(format!("Unknown potion: {bad}"));
            }
        }
        Ok(Self { items, contents })
    }

    fn accepts(&self, stack: &Stack) -> bool {
        self.items.contains(&stack.item) && self.contents.as_ref().is_none_or(|predicate| predicate.test(stack))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    input: Input,
    reagent: Input,
    output_potion: Option<Potion>,
}

impl Recipe {
    pub(super) fn parse(v: &Value, items: &Tags, potions: &Tags) -> Result<Self, String> {
        let input = Input::parse(&v["input"], items, potions)?;
        let reagent = Input::parse(&v["reagent"], items, potions)?;
        let template = &v["output"];
        let mut output_potion = None;
        let components = &template["components"];
        if let Some(contents) =
            components.get("minecraft:potion_contents").or_else(|| components.get("potion_contents"))
        {
            if let Some(id) = contents.as_str().or_else(|| contents["potion"].as_str()) {
                output_potion = Some(Potion::from_id(id).ok_or_else(|| format!("Unknown output potion: {id}"))?);
            } else if !contents.is_object() || contents.get("potion").is_some() {
                return Err("Invalid potion contents".into());
            }
        }
        Ok(Self { input, reagent, output_potion })
    }

    pub(super) fn apply_potion(&self, out: &mut Stack) {
        if let Some(potion) = self.output_potion {
            let name = crate::content::advanced_tooltip::java_id(out);
            crate::loot_data::function::set_potion(out, bare(&name), potion);
        }
    }
}

/// Expand the existing built-in mixes once when a pack first changes
/// brewing. Each mix has a stable id, also for splash and lingering bottles.
struct Builtin {
    id: String,
    bottle: Item,
    potion: Potion,
    reagent: Item,
}

static BUILTINS: LazyLock<Vec<Builtin>> = LazyLock::new(|| {
    let mut mixes = Vec::new();
    let items: BTreeSet<_> = Item::creative_palette().map(|i| i.0).collect();
    for reagent in items.into_iter().map(Item).filter(|&i| crate::world::brewing::builtin_ingredient(i)) {
        let name = crate::content::advanced_tooltip::item_java_id(reagent);
        for potion in Potion::all() {
            for (kind, bottle) in [
                ("potion", Stack::new(Item::potion(potion), 1)),
                ("splash_potion", Stack::new(Item::splash_potion(potion), 1)),
                ("lingering_potion", Stack::lingering_potion(potion)),
            ] {
                if builtin_stack(bottle, reagent).is_some() {
                    let id = format!("minecraft:brewing/{kind}_{}_{name}", potion.info().id);
                    mixes.push(Builtin { id, bottle: bottle.item, potion, reagent });
                }
            }
        }
    }
    mixes
});

pub(super) fn builtin(id: &str) -> bool {
    id.starts_with("minecraft:brewing/") && BUILTINS.iter().any(|mix| mix.id == id)
}

#[test]
fn builtin_ids_match_every_reference_brewing_path() {
    let base: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/brewing.json")).unwrap();
    let added: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4/freezing.json")).unwrap();
    let mut expected: BTreeSet<_> =
        base["recipes"].as_array().unwrap().iter().map(|recipe| recipe["path"].as_str().unwrap().to_string()).collect();
    expected.extend(
        added["brewing"].as_object().unwrap().keys().map(|name| format!("data/minecraft/recipe/brewing/{name}.json")),
    );
    let actual: BTreeSet<_> =
        BUILTINS.iter().map(|mix| format!("data/minecraft/recipe/{}.json", bare(&mix.id))).collect();
    assert_eq!(expected.len(), 292);
    assert_eq!(BUILTINS.len(), expected.len());
    assert_eq!(actual, expected);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    Builtin(usize),
    Pack(usize),
}

impl Rule {
    fn mix(self, recipes: &[PackRecipe], bottle: Stack, reagent: Stack) -> Option<Stack> {
        match self {
            Self::Builtin(i) => {
                let rule = &BUILTINS[i];
                if reagent.item == rule.reagent
                    && bottle.item == rule.bottle
                    && super::potion_of(bottle) == Some(rule.potion)
                {
                    return builtin_stack(bottle, reagent.item);
                }
            }
            Self::Pack(i) => {
                let Shape::Brewing(recipe) = &recipes.get(i)?.shape else { return None };
                if recipe.input.accepts(&bottle) && recipe.reagent.accepts(&reagent) {
                    return recipes[i].result();
                }
            }
        }
        None
    }
}

/// `RecipeManager.CachedCheck` belongs to a stand, not to a player.
/// Numeric indices are only hints within one install and are never saved.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hint(Option<(u64, Rule)>);

// The cache is not part of the saved block entity's contents.
impl PartialEq for Hint {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Only built when a pack adds or replaces a brewing recipe. Candidates
/// are bucketed by reagent, in registry order (path, then namespace).
#[derive(Debug, Default)]
pub(crate) struct Index {
    inputs: BTreeSet<u16>,
    reagents: BTreeMap<u16, Vec<Rule>>,
}

impl Index {
    pub(super) fn build(recipes: &[PackRecipe], replaced: &BTreeSet<String>) -> Option<Box<Self>> {
        if !recipes.iter().any(|r| matches!(r.shape, Shape::Brewing(_)))
            && !replaced.iter().any(|id| id.starts_with("brewing/"))
        {
            return None;
        }
        let mut ordered = BTreeMap::new();
        for (i, mix) in BUILTINS.iter().enumerate() {
            if !replaced.contains(bare(&mix.id)) {
                let (ns, path) = mix.id.split_once(':').unwrap();
                ordered.insert((path, ns), Rule::Builtin(i));
            }
        }
        for (i, recipe) in recipes.iter().enumerate() {
            if matches!(recipe.shape, Shape::Brewing(_)) {
                let (ns, path) = recipe.id.split_once(':').unwrap_or(("minecraft", &recipe.id));
                ordered.insert((path, ns), Rule::Pack(i));
            }
        }
        let mut index = Box::<Self>::default();
        for rule in ordered.into_values() {
            match rule {
                Rule::Builtin(i) => {
                    let mix = &BUILTINS[i];
                    index.inputs.insert(mix.bottle.0);
                    index.reagents.entry(mix.reagent.0).or_default().push(rule);
                }
                Rule::Pack(i) => {
                    let Shape::Brewing(recipe) = &recipes[i].shape else { unreachable!() };
                    index.inputs.extend(recipe.input.items.iter().map(|item| item.0));
                    for item in &recipe.reagent.items {
                        index.reagents.entry(item.0).or_default().push(rule);
                    }
                }
            }
        }
        Some(index)
    }

    pub(crate) fn input(&self, item: Item) -> bool {
        self.inputs.contains(&item.0)
    }

    pub(crate) fn reagent(&self, item: Item) -> bool {
        self.reagents.contains_key(&item.0)
    }

    pub(crate) fn mix(
        &self,
        generation: u64,
        recipes: &[PackRecipe],
        bottle: Stack,
        reagent: Stack,
        last: &mut Hint,
    ) -> Option<Stack> {
        if let Some((cached, rule)) = last.0
            && cached == generation
            && let Some(out) = rule.mix(recipes, bottle, reagent)
        {
            return Some(out);
        }
        for &rule in self.reagents.get(&reagent.item.0)? {
            if let Some(out) = rule.mix(recipes, bottle, reagent) {
                last.0 = Some((generation, rule));
                return Some(out);
            }
        }
        None
    }
}
