//! v1.10 Track 6 (DEF-03): the eleven `DataComponentPredicate` types v1.8
//! parsed but never matched, as Java 26.4's
//! `net.minecraft.core.component.predicates` test them:
//! `attribute_modifiers`, `bundle_contents`, `container`,
//! `firework_explosion`, `fireworks`, `jukebox_playable`,
//! `potion_contents`, `trim`, `villager/variant`, `writable_book_content`
//! and `written_book_content`.
//!
//! Each is a `SingleComponentItemPredicate`: it fails when the stack has no
//! such component and otherwise tests the component's value. A stack's
//! component map holds its item's defaults, so a diamond sword has its
//! attack modifiers and a bundle its empty contents without storing them;
//! the defaults come from the 26.4 data generator's reports
//! (`tests/fixtures/java/26.4/item_predicates.json`, made by
//! `tools/extract_java_item_predicate_fixtures.py`). The collections use
//! Java's `CollectionPredicate` (`contains`, `count`, `size`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

use super::number::Bounds;
use super::predicate::{EffectPred, ItemPred};
use super::{Ids, full_id, json_bool};
use crate::inventory::Stack;
use crate::inventory::components::Payload;
use crate::item::Item;

fn object(v: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    v.as_object().ok_or_else(|| format!("Not a map: {v}"))
}

fn opt_flag(v: &Value, key: &str) -> Result<Option<bool>, String> {
    v.get(key).map(|b| json_bool(b).ok_or_else(|| format!("Not a boolean: {b}"))).transpose()
}

fn opt_text(v: &Value, key: &str) -> Result<Option<String>, String> {
    v.get(key).map(|s| s.as_str().map(str::to_string).ok_or_else(|| format!("Not a string: {s}"))).transpose()
}

/// `CollectionPredicate`: `contains` (each test passed by some element),
/// `count` (each test passed by a number of elements within its bounds)
/// and `size`.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection<P> {
    pub contains: Option<Vec<P>>,
    pub count: Option<Vec<(P, Bounds)>>,
    pub size: Option<Bounds>,
}

impl<P> Collection<P> {
    fn parse(v: &Value, element: &dyn Fn(&Value) -> Result<P, String>) -> Result<Self, String> {
        object(v)?;
        let contains = match v.get("contains") {
            Some(c) => Some(c.as_array().ok_or("Not a list")?.iter().map(element).collect::<Result<_, _>>()?),
            None => None,
        };
        let count = match v.get("count") {
            Some(c) => Some(
                c.as_array()
                    .ok_or("Not a list")?
                    .iter()
                    .map(|e| {
                        let test = element(e.get("test").ok_or("No key test in MapLike")?)?;
                        let count = Bounds::parse(e.get("count").ok_or("No key count in MapLike")?)?;
                        Ok((test, count))
                    })
                    .collect::<Result<_, String>>()?,
            ),
            None => None,
        };
        Ok(Self { contains, count, size: Bounds::opt(v, "size")? })
    }

    /// `CollectionPredicate.test`. `Multiple` contents remove each test an
    /// element passes and succeed once none is left; an empty list passes.
    pub fn test<T>(&self, values: &[T], pass: impl Fn(&P, &T) -> bool) -> bool {
        if let Some(tests) = &self.contains
            && !tests.is_empty()
        {
            let mut left: Vec<&P> = tests.iter().collect();
            let mut met = false;
            for v in values {
                left.retain(|p| !pass(p, v));
                if left.is_empty() {
                    met = true;
                    break;
                }
            }
            if !met {
                return false;
            }
        }
        if let Some(counts) = &self.count
            && !counts.iter().all(|(p, b)| b.matches(values.iter().filter(|v| pass(p, v)).count() as f64))
        {
            return false;
        }
        self.size.is_none_or(|b| b.matches(values.len() as f64))
    }
}

/// `AttributeModifiersPredicate.EntryPredicate`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModifierPred {
    pub attribute: Option<Ids>,
    pub id: Option<String>,
    pub amount: Option<Bounds>,
    pub operation: Option<String>,
    pub slot: Option<String>,
}

const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];
/// `EquipmentSlotGroup`'s names.
const SLOT_GROUPS: [&str; 11] =
    ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];

impl ModifierPred {
    fn parse(v: &Value) -> Result<Self, String> {
        object(v)?;
        let operation = opt_text(v, "operation")?;
        if let Some(o) = &operation
            && !OPERATIONS.contains(&o.as_str())
        {
            return Err(format!("Unknown element name:{o}"));
        }
        let slot = opt_text(v, "slot")?;
        if let Some(s) = &slot
            && !SLOT_GROUPS.contains(&s.as_str())
        {
            return Err(format!("Unknown element name:{s}"));
        }
        Ok(Self {
            attribute: v.get("attribute").map(Ids::parse).transpose()?,
            id: opt_text(v, "id")?.map(|i| full_id(&i)),
            amount: Bounds::opt(v, "amount")?,
            operation,
            slot,
        })
    }

    fn test(&self, m: &Modifier) -> bool {
        self.attribute.as_ref().is_none_or(|a| a.has("attribute", &m.attribute))
            && self.id.as_ref().is_none_or(|id| *id == m.id)
            && self.amount.is_none_or(|b| b.matches(m.amount))
            && self.operation.as_ref().is_none_or(|o| *o == m.operation)
            && self.slot.as_ref().is_none_or(|s| *s == m.slot)
    }
}

/// `FireworkExplosionPredicate.FireworkPredicate`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ExplosionPred {
    pub shape: Option<String>,
    pub twinkle: Option<bool>,
    pub trail: Option<bool>,
}

const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];

impl ExplosionPred {
    fn parse(v: &Value) -> Result<Self, String> {
        object(v)?;
        let shape = opt_text(v, "shape")?;
        if let Some(s) = &shape
            && !SHAPES.contains(&s.as_str())
        {
            return Err(format!("Unknown element name:{s}"));
        }
        Ok(Self { shape, twinkle: opt_flag(v, "has_twinkle")?, trail: opt_flag(v, "has_trail")? })
    }

    fn test(&self, e: &crate::content::fireworks::Explosion) -> bool {
        self.shape.as_ref().is_none_or(|s| s == e.shape.name())
            && self.twinkle.is_none_or(|t| t == e.twinkle)
            && self.trail.is_none_or(|t| t == e.trail)
    }
}

/// `WrittenBookPredicate.PagePredicate`: a text component, which a page
/// equals only when it is the same component. The game's pages are plain
/// text, `Component.literal(page)`, so only a literal (a string, or a
/// compound with `text` alone) can equal one.
#[derive(Clone, Debug, PartialEq)]
pub struct PagePred(pub Option<String>);

impl PagePred {
    fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(s) => Ok(Self(Some(s.clone()))),
            Value::Object(o) => {
                crate::text::from_json(v).ok_or_else(|| format!("Not a text component: {v}"))?;
                let literal = (o.len() == 1).then(|| o.get("text").and_then(Value::as_str)).flatten();
                Ok(Self(literal.map(str::to_string)))
            }
            Value::Array(_) => {
                crate::text::from_json(v).ok_or_else(|| format!("Not a text component: {v}"))?;
                Ok(Self(None))
            }
            _ => Err(format!("Not a text component: {v}")),
        }
    }
}

/// The predicate types v1.10 Track 6 added to [`super::predicate::ComponentPred`].
#[derive(Clone, Debug, PartialEq)]
pub enum More {
    AttributeModifiers(Option<Collection<ModifierPred>>),
    Bundle(Option<Collection<ItemPred>>),
    Container(Option<Collection<ItemPred>>),
    FireworkExplosion(ExplosionPred),
    Fireworks(Option<Collection<ExplosionPred>>, Option<Bounds>),
    JukeboxPlayable(Option<Ids>),
    /// `potions` and `effects` (each element a `MobEffectsPredicate`, a
    /// map of effect tests one of which must name the instance's effect).
    Potions(Option<Ids>, Option<Collection<Vec<EffectPred>>>),
    Trim(Option<Ids>, Option<Ids>),
    VillagerVariant(Ids),
    WritableBook(Option<Collection<String>>),
    WrittenBook {
        pages: Option<Collection<PagePred>>,
        author: Option<String>,
        title: Option<String>,
        generation: Option<Bounds>,
        resolved: Option<bool>,
    },
}

fn effects(v: &Value) -> Result<Vec<EffectPred>, String> {
    object(v)?
        .iter()
        .map(|(id, e)| {
            object(e)?;
            Ok(EffectPred {
                id: full_id(id),
                amplifier: Bounds::opt(e, "amplifier")?,
                duration: Bounds::opt(e, "duration")?,
                ambient: opt_flag(e, "ambient")?,
                visible: opt_flag(e, "visible")?,
            })
        })
        .collect()
}

impl More {
    /// The predicate for a short id, `None` for one this module doesn't own.
    pub fn parse(id: &str, p: &Value) -> Option<Result<Self, String>> {
        let items = |v: &Value| -> Result<Option<Collection<ItemPred>>, String> {
            object(v)?;
            v.get("items").map(|c| Collection::parse(c, &ItemPred::parse)).transpose()
        };
        Some((|| -> Result<Self, String> {
            Ok(match id {
                "attribute_modifiers" => {
                    object(p)?;
                    More::AttributeModifiers(
                        p.get("modifiers").map(|c| Collection::parse(c, &ModifierPred::parse)).transpose()?,
                    )
                }
                "bundle_contents" => More::Bundle(items(p)?),
                "container" => More::Container(items(p)?),
                "firework_explosion" => More::FireworkExplosion(ExplosionPred::parse(p)?),
                "fireworks" => {
                    object(p)?;
                    More::Fireworks(
                        p.get("explosions").map(|c| Collection::parse(c, &ExplosionPred::parse)).transpose()?,
                        Bounds::opt(p, "flight_duration")?,
                    )
                }
                "jukebox_playable" => {
                    object(p)?;
                    More::JukeboxPlayable(p.get("song").map(Ids::parse).transpose()?)
                }
                "potion_contents" => {
                    object(p)?;
                    More::Potions(
                        p.get("potions").map(Ids::parse).transpose()?,
                        p.get("effects").map(|c| Collection::parse(c, &effects)).transpose()?,
                    )
                }
                "trim" => {
                    object(p)?;
                    More::Trim(
                        p.get("material").map(Ids::parse).transpose()?,
                        p.get("pattern").map(Ids::parse).transpose()?,
                    )
                }
                // `VillagerTypePredicate.CODEC` is the holder set itself.
                "villager/variant" => More::VillagerVariant(Ids::parse(p)?),
                "writable_book_content" => {
                    object(p)?;
                    let page = |v: &Value| v.as_str().map(str::to_string).ok_or_else(|| format!("Not a string: {v}"));
                    More::WritableBook(p.get("pages").map(|c| Collection::parse(c, &page)).transpose()?)
                }
                "written_book_content" => {
                    object(p)?;
                    More::WrittenBook {
                        pages: p.get("pages").map(|c| Collection::parse(c, &PagePred::parse)).transpose()?,
                        author: opt_text(p, "author")?,
                        title: opt_text(p, "title")?,
                        generation: Bounds::opt(p, "generation")?,
                        resolved: opt_flag(p, "resolved")?,
                    }
                }
                _ => return Err(String::new()),
            })
        })())
        .filter(|r| !matches!(r, Err(e) if e.is_empty()))
    }

    /// `SingleComponentItemPredicate.matches` on a stack: false without
    /// the component.
    pub fn test(&self, stack: &Stack) -> bool {
        match self {
            More::AttributeModifiers(list) => {
                let Some(mods) = modifiers(stack) else { return false };
                list.as_ref().is_none_or(|c| c.test(&mods, ModifierPred::test))
            }
            More::Bundle(list) => {
                let Some(items) = bundle(stack) else { return false };
                list.as_ref().is_none_or(|c| c.test(&items, |p, s| p.test(Some(s))))
            }
            More::Container(list) => {
                let Some(items) = container(stack) else { return false };
                list.as_ref().is_none_or(|c| c.test(&items, |p, s| p.test(Some(s))))
            }
            More::FireworkExplosion(p) => match payload(stack) {
                Some(Payload::Explosion(e)) => p.test(e),
                _ => false,
            },
            More::Fireworks(list, flight) => {
                let Some((duration, explosions)) = fireworks(stack) else { return false };
                list.as_ref().is_none_or(|c| c.test(explosions, ExplosionPred::test))
                    && flight.is_none_or(|b| b.matches(f64::from(duration)))
            }
            More::JukeboxPlayable(song) => {
                let Some(have) = defaults().songs.get(&item_id(stack)) else { return false };
                song.as_ref().is_none_or(|s| s.has("jukebox_song", have))
            }
            More::Potions(potions, list) => {
                if !has_default(stack, "potion_contents") {
                    return false;
                }
                let potion = potion_of(stack);
                if let Some(ids) = potions
                    && !potion.is_some_and(|p| ids.has("potion", p.info().id))
                {
                    return false;
                }
                // `PotionContents.getAllEffects`: the potion's instances,
                // neither ambient nor hidden.
                let all: Vec<(String, u8, u32)> =
                    potion.into_iter().flat_map(|p| p.effects()).map(|(e, a, d)| (full_id(e.id()), a, d)).collect();
                list.as_ref().is_none_or(|c| {
                    c.test(&all, |map, (id, amplifier, duration)| {
                        map.iter().find(|e| e.id == *id).is_some_and(|e| {
                            e.amplifier.is_none_or(|b| b.matches(f64::from(*amplifier)))
                                && e.duration.is_none_or(|b| b.matches(f64::from(*duration)))
                                && e.ambient.is_none_or(|a| !a)
                                && e.visible.is_none_or(|v| v)
                        })
                    })
                })
            }
            More::Trim(material, pattern) => stack.trim.is_some_and(|t| {
                material.as_ref().is_none_or(|m| m.has("trim_material", t.material.name()))
                    && pattern.as_ref().is_none_or(|p| p.has("trim_pattern", t.pattern.name()))
            }),
            More::VillagerVariant(types) => {
                crate::inventory::components::villager_variant(stack).is_some_and(|t| types.has("villager_type", t))
            }
            More::WritableBook(list) => {
                let pages: &[String] = match payload(stack) {
                    Some(Payload::WritableBook(pages)) => pages,
                    _ if has_default(stack, "writable_book_content") => &[],
                    _ => return false,
                };
                list.as_ref().is_none_or(|c| c.test(pages, |want, have| want == have))
            }
            More::WrittenBook { pages, author, title, generation, resolved } => {
                let Some(Payload::WrittenBook(b)) = payload(stack) else { return false };
                author.as_ref().is_none_or(|a| *a == b.author)
                    && title.as_ref().is_none_or(|t| *t == b.title)
                    && generation.is_none_or(|g| g.matches(f64::from(b.generation)))
                    && resolved.is_none_or(|r| r == b.resolved)
                    && pages.as_ref().is_none_or(|c| c.test(&b.pages, |want, have| want.0.as_ref() == Some(have)))
            }
        }
    }
}

/// One `ItemAttributeModifiers.Entry`.
#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    pub attribute: String,
    pub amount: f64,
    pub id: String,
    pub operation: String,
    pub slot: String,
}

struct Defaults {
    modifiers: HashMap<String, Vec<Modifier>>,
    songs: HashMap<String, String>,
    has: HashMap<String, Vec<String>>,
}

fn defaults() -> &'static Defaults {
    static DEFAULTS: OnceLock<Defaults> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/item_predicates.json"))
            .expect("item_predicates.json");
        let modifiers = v["attribute_modifiers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(item, list)| {
                let mods = list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|m| Modifier {
                        attribute: full_id(m[0].as_str().unwrap_or_default()),
                        amount: m[1].as_f64().unwrap_or_default(),
                        id: full_id(m[2].as_str().unwrap_or_default()),
                        operation: m[3].as_str().unwrap_or_default().to_string(),
                        slot: m[4].as_str().unwrap_or("any").to_string(),
                    })
                    .collect();
                (item.clone(), mods)
            })
            .collect();
        let songs = v["jukebox_playable"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(item, s)| Some((item.clone(), s.as_str()?.to_string())))
            .collect();
        let has = v["has_default"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(c, items)| (c.clone(), items.as_object().into_iter().flatten().map(|(i, _)| i.clone()).collect()))
            .collect();
        Defaults { modifiers, songs, has }
    })
}

fn item_id(stack: &Stack) -> String {
    crate::content::advanced_tooltip::java_id(stack)
}

fn has_default(stack: &Stack, component: &str) -> bool {
    defaults().has.get(component).is_some_and(|items| items.contains(&item_id(stack)))
}

/// Whether the stack's item has `component` (a short id) by default, of
/// the ones the 26.4 fixture records (`bundle_contents`, `container`,
/// `fireworks`, `potion_contents`, `writable_book_content`,
/// `jukebox_playable`).
pub fn has_default_component(stack: &Stack, component: &str) -> bool {
    if component == "jukebox_playable" {
        return defaults().songs.contains_key(&item_id(stack));
    }
    has_default(stack, component)
}

fn payload(stack: &Stack) -> Option<&'static Payload> {
    stack.payload.map(|p| p.get())
}

/// The stack's `attribute_modifiers`: every item has the component, most
/// with an empty list. The game keeps no modifiers of a stack's own, so
/// this is the item's default.
pub fn modifiers(stack: &Stack) -> Option<Vec<Modifier>> {
    Some(defaults().modifiers.get(&item_id(stack)).cloned().unwrap_or_default())
}

fn bundle(stack: &Stack) -> Option<Vec<Stack>> {
    match payload(stack) {
        Some(Payload::Bundle(items)) => Some(items.clone()),
        _ if has_default(stack, "bundle_contents") => Some(Vec::new()),
        _ => None,
    }
}

/// `ItemContainerContents.nonEmptyItems`.
fn container(stack: &Stack) -> Option<Vec<Stack>> {
    match payload(stack) {
        Some(Payload::Container(slots)) => Some(slots.iter().flatten().filter(|s| s.count > 0).copied().collect()),
        _ if has_default(stack, "container") => Some(Vec::new()),
        _ => None,
    }
}

/// A rocket's `fireworks` (a crossbow's payload rocket is its charged
/// projectile, not its own component).
fn fireworks(stack: &Stack) -> Option<(u8, &'static [crate::content::fireworks::Explosion])> {
    if matches!(stack.item, Item::CROSSBOW | Item::CHARGED_CROSSBOW) {
        return None;
    }
    match payload(stack) {
        Some(Payload::Fireworks(f)) => Some((f.flight, &f.explosions)),
        _ if has_default(stack, "fireworks") => Some((1, &[])),
        _ => None,
    }
}

/// `potion_contents`' potion.
fn potion_of(stack: &Stack) -> Option<crate::potion::Potion> {
    stack
        .item
        .as_potion()
        .or_else(|| stack.item.as_splash_potion())
        .or_else(|| stack.lingering_contents())
        .or_else(|| stack.arrow_potion().filter(|_| stack.item == Item::TIPPED_ARROW))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::predicate::ComponentPred;
    use super::*;
    use crate::content::fireworks::{Explosion, Fireworks, Shape};
    use crate::inventory::components::{Trim, TrimMaterial, TrimPattern, WrittenBook};

    fn item(id: &str) -> Stack {
        Stack::new(crate::java_registry::item(id, "").unwrap_or_else(|| panic!("{id}")), 1)
    }

    fn test(id: &str, p: Value, stack: &Stack) -> bool {
        let pred = ComponentPred::parse(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        assert!(matches!(pred, ComponentPred::More(_)), "{id} is one of the eleven");
        pred.test(stack)
    }

    #[test]
    fn attribute_modifiers_read_the_items_defaults() {
        let sword = item("diamond_sword");
        let damage = json!({"modifiers": {"contains": [{"attribute": "attack_damage", "amount": 6.0}]}});
        assert!(test("attribute_modifiers", damage, &sword));
        let wrong = json!({"modifiers": {"contains": [{"attribute": "attack_damage", "amount": {"min": 7.0}}]}});
        assert!(!test("attribute_modifiers", wrong, &sword));
        let slot = json!({"modifiers": {"count": [{"test": {"slot": "mainhand"}, "count": 2}]}});
        assert!(test("attribute_modifiers", slot, &sword));
        let id = json!({"modifiers": {"contains": [{"id": "base_attack_speed", "operation": "add_value"}]}});
        assert!(test("attribute_modifiers", id, &sword));
        // Every item has the component; dirt's list is empty.
        assert!(test("attribute_modifiers", json!({}), &item("dirt")));
        assert!(test("attribute_modifiers", json!({"modifiers": {"size": 0}}), &item("dirt")));
        assert!(!test("attribute_modifiers", json!({"modifiers": {"size": 0}}), &sword));
        let helmet = json!({"modifiers": {"contains": [{"attribute": ["armor", "armor_toughness"], "slot": "head"}]}});
        assert!(test("attribute_modifiers", helmet, &item("diamond_helmet")));
        let bad = json!({"modifiers": {"contains": [{"slot": "elbow"}]}});
        assert!(ComponentPred::parse("attribute_modifiers", &bad).is_err());
    }

    #[test]
    fn bundles_and_containers_test_their_items() {
        let dirt = Stack::new(crate::world::block::Block::DIRT, 3);
        let bundle = item("bundle").with_payload(Payload::Bundle(vec![dirt]));
        let three = json!({"items": {"contains": [{"items": "dirt", "count": 3}]}});
        assert!(test("bundle_contents", three.clone(), &bundle));
        assert!(!test("bundle_contents", json!({"items": {"contains": [{"items": "stone"}]}}), &bundle));
        // An empty bundle has the (default) component, stone has none.
        assert!(test("bundle_contents", json!({"items": {"size": 0}}), &item("bundle")));
        assert!(!test("bundle_contents", json!({}), &item("stone")));

        let shulker = item("shulker_box").with_payload(Payload::Container(vec![None, Some(dirt)]));
        assert!(test("container", three, &shulker));
        // `nonEmptyItems`: the empty slot isn't counted.
        assert!(test("container", json!({"items": {"size": 1}}), &shulker));
        assert!(test("container", json!({}), &item("chest")), "a chest has an empty container");
        assert!(!test("container", json!({}), &item("stone")));
        // Two `contains` tests may be met by one element.
        let both = json!({"items": {"contains": [{"items": "dirt"}, {"count": {"min": 2}}]}});
        assert!(test("container", both, &shulker));
    }

    #[test]
    fn fireworks_and_explosions() {
        let star =
            Explosion { shape: Shape::Creeper, colors: vec![1], fade_colors: vec![], trail: true, twinkle: false };
        let star_item = item("firework_star").with_payload(Payload::Explosion(star.clone()));
        assert!(test("firework_explosion", json!({"shape": "creeper", "has_trail": true}), &star_item));
        assert!(!test("firework_explosion", json!({"has_twinkle": true}), &star_item));
        assert!(!test("firework_explosion", json!({}), &item("firework_star")), "a blank star has none");
        assert!(ComponentPred::parse("firework_explosion", &json!({"shape": "square"})).is_err());

        assert!(test("fireworks", json!({"flight_duration": 1}), &item("firework_rocket")), "the default");
        let rocket =
            item("firework_rocket").with_payload(Payload::Fireworks(Fireworks { flight: 3, explosions: vec![star] }));
        let p = json!({"flight_duration": {"min": 2}, "explosions": {"contains": [{"shape": "creeper"}]}});
        assert!(test("fireworks", p, &rocket));
        assert!(!test("fireworks", json!({"explosions": {"size": 0}}), &rocket));
    }

    #[test]
    fn songs_potions_trims_and_villager_types() {
        assert!(test("jukebox_playable", json!({"song": "cat"}), &item("music_disc_cat")));
        assert!(test("jukebox_playable", json!({"song": ["11", "minecraft:cat"]}), &item("music_disc_cat")));
        assert!(!test("jukebox_playable", json!({"song": "13"}), &item("music_disc_cat")));
        assert!(!test("jukebox_playable", json!({}), &item("stone")));

        let swift = Stack::new(Item::potion(crate::potion::Potion::from_id("strong_swiftness").unwrap()), 1);
        assert!(test("potion_contents", json!({"potions": "strong_swiftness"}), &swift));
        assert!(!test("potion_contents", json!({"potions": ["swiftness"]}), &swift));
        let fast = json!({"effects": {"contains": [{"minecraft:speed": {"amplifier": 1, "duration": {"min": 1000}}}]}});
        assert!(test("potion_contents", fast, &swift));
        let ambient = json!({"effects": {"contains": [{"speed": {"ambient": true}}]}});
        assert!(!test("potion_contents", ambient, &swift));
        assert!(!test("potion_contents", json!({}), &item("stone")));

        let mut chest = item("iron_chestplate");
        chest.trim = Some(Trim { pattern: TrimPattern::from_name("coast").unwrap(), material: TrimMaterial::Gold });
        assert!(test("trim", json!({"material": "gold", "pattern": ["coast", "dune"]}), &chest));
        assert!(!test("trim", json!({"material": "iron"}), &chest));
        assert!(!test("trim", json!({}), &item("iron_chestplate")));

        let egg = item("villager_spawn_egg").with_payload(Payload::VillagerVariant(6));
        assert_eq!(crate::inventory::components::villager_variant(&egg), Some("taiga"));
        assert!(test("villager/variant", json!("taiga"), &egg));
        assert!(test("villager/variant", json!(["minecraft:snow", "taiga"]), &egg));
        assert!(!test("villager/variant", json!("plains"), &egg));
        assert!(!test("villager/variant", json!("plains"), &item("villager_spawn_egg")));
    }

    #[test]
    fn books_test_their_pages() {
        let blank = item("writable_book");
        assert!(test("writable_book_content", json!({"pages": {"size": 0}}), &blank));
        let book = item("writable_book").with_payload(Payload::WritableBook(vec!["one".into(), "two".into()]));
        assert!(test("writable_book_content", json!({"pages": {"contains": ["two"], "size": 2}}), &book));
        assert!(!test("writable_book_content", json!({"pages": {"contains": ["three"]}}), &book));

        let written = item("written_book").with_payload(Payload::WrittenBook(WrittenBook {
            title: "Tale".into(),
            author: "Alex".into(),
            generation: 1,
            pages: vec!["Once".into()],
            resolved: true,
        }));
        let p = json!({"author": "Alex", "title": "Tale", "generation": {"max": 1}, "resolved": true});
        assert!(test("written_book_content", p, &written));
        assert!(test("written_book_content", json!({"pages": {"contains": [{"text": "Once"}]}}), &written));
        assert!(test("written_book_content", json!({"pages": {"contains": ["Once"]}}), &written));
        // A styled page is another component than the plain one.
        let bold = json!({"pages": {"contains": [{"text": "Once", "bold": true}]}});
        assert!(!test("written_book_content", bold, &written));
        assert!(!test("written_book_content", json!({"generation": 0}), &written));
        assert!(!test("written_book_content", json!({}), &item("written_book")), "no default");
    }

    /// `/give` takes the payload components, which the predicates then see.
    #[test]
    fn give_takes_the_components_the_predicates_read() {
        let egg =
            crate::agent::item_argument::parse(r#"villager_spawn_egg[villager/variant="minecraft:desert"]"#).unwrap();
        assert!(test("villager/variant", json!("desert"), &egg));
        let bundle = crate::agent::item_argument::parse(r#"bundle[bundle_contents=[{id:"dirt",count:2}]]"#).unwrap();
        assert!(test("bundle_contents", json!({"items": {"contains": [{"items": "dirt", "count": 2}]}}), &bundle));
        assert!(crate::agent::item_argument::parse(r#"stone[villager/variant="minecraft:moon"]"#).is_err());
    }
}
