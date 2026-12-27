//! v1.4 (DEF-01): what earns Java 26.3's advancements.
//!
//! Every criterion of `advancements.json` is read once into a [`Rule`] of
//! compact tests, filed under its trigger. An event ([`Fact`]) meets only the
//! rules of its trigger that the player still lacks. A condition the matcher
//! doesn't know is an error ([`rules`] panics, and a test reads them all), so
//! none can match or fail unnoticed.
//!
//! What Java checks each tick (where the player is, falls, levitation, the
//! effects that changed) is in [`PlayerSession::tick_advancements`]; the rest
//! is reported where it happens.

use std::cell::OnceCell;
use std::sync::OnceLock;

use glam::{DVec3, IVec3};
use rustc_hash::FxHashSet;
use serde_json::{Map, Value};

use super::PlayerSession;
use super::events::{Blow, Fact, PlayerEvent, Subject, Trigger};
use super::interact::Used;
use super::placement::Outcome;
use crate::advancement::{self, AdvancementId};
use crate::datapack::active::{self, Active};
use crate::enchant::Enchantment;
use crate::entity::{Entities, MobKind};
use crate::inventory::Stack;
use crate::item::Item;
use crate::rules::GameMode;
use crate::simulation::effects::Effect;
use crate::survival_items::bucket;
use crate::world::World;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::terrain::Dimension;
use crate::world::utilities::interact::Effect as Utility;

/// `PlayerTrigger`s of `location` run every 20 ticks (`ServerPlayer.tick`).
const LOCATION_TICKS: u32 = 20;

/// One criterion: its advancement, its place in the list, and what must hold.
struct Rule {
    id: AdvancementId,
    criterion: usize,
    conditions: Vec<Condition>,
}

enum Condition {
    Player(Test),
    Entity(Test),
    /// `Fact::others` at this place.
    Other(usize, Test),
    /// Each takes a different one of the victims.
    Victims(Vec<Test>),
    UniqueTypes(usize),
    Item(Items),
    /// Each is somewhere in the inventory; one alone is the changed stack.
    Inventory(Vec<Items>),
    /// Each takes a different ingredient.
    Ingredients(Vec<Items>),
    Blocks(Blocks),
    Place(Place),
    Id(Vec<String>),
    Count(Range),
    Blow(BlowTest),
    Hit {
        blow: Option<BlowTest>,
        blocked: Option<bool>,
        dealt: Range,
    },
    Distance(Distance),
    StartY(Range),
    Effects(Vec<Effect>),
    To(Dimension),
}

/// `MinMaxBounds`.
#[derive(Clone, Copy, Debug)]
struct Range {
    min: f64,
    max: f64,
}

impl Range {
    const ANY: Range = Range { min: f64::NEG_INFINITY, max: f64::INFINITY };

    fn holds(self, n: f64) -> bool {
        n >= self.min && n <= self.max
    }
}

/// `DistancePredicate`, the parts the data uses.
struct Distance {
    y: Range,
    horizontal: Range,
    absolute: Range,
}

impl Distance {
    fn holds(&self, a: DVec3, b: DVec3) -> bool {
        // `DistancePredicate.matches` compares in floats.
        let d = (a - b).as_vec3().abs().as_dvec3();
        self.y.holds(d.y) && self.horizontal.holds(d.x.hypot(d.z)) && self.absolute.holds(d.length())
    }
}

/// `EntityPredicate` and the loot conditions around it.
enum Test {
    All(Vec<Test>),
    Any(Vec<Test>),
    Not(Box<Test>),
    Kind(Vec<String>),
    Baby(bool),
    Biome(String),
    Dimension(Dimension),
    Structure(Structure),
    Y(Range),
    Distance(Distance),
    Gear(Gear, Items),
    Variant(&'static str, String),
    Vehicle { kind: Vec<String>, passenger: Option<Vec<String>> },
    SteppingOn(Blocks),
    LookingAt(Vec<String>),
    Fires(u32),
}

#[derive(Clone, Copy)]
enum Gear {
    Armor(usize),
    Body,
}

#[derive(Clone, Copy)]
enum Structure {
    Fortress,
    Bastion,
    Stronghold,
    EndCity,
    TrialChambers,
}

/// `ItemPredicate`.
#[derive(Default)]
struct Items {
    /// Java ids; none means any item.
    ids: Option<Vec<String>>,
    enchantment: Option<(Enchantment, u8)>,
    jukebox: bool,
    damage: Option<u16>,
    ominous: bool,
}

/// Block states, by id.
type Blocks = FxHashSet<u16>;

/// The `location` of block triggers: tests of a cell and the tool.
enum Place {
    All(Vec<Place>),
    Any(Vec<Place>),
    Block(IVec3, Blocks),
    Biome(String),
    Smokey(bool),
    Tool(Items),
}

/// `DamageSourcePredicate`.
#[derive(Default)]
struct BlowTest {
    direct: Option<Vec<String>>,
    weapon: Option<Items>,
    /// Damage types, and whether the source must be one of them.
    tags: Vec<(Vec<String>, bool)>,
}

// ---------------------------------------------------------------------------
// Reading the data

type Read<T> = Result<T, String>;

fn bare(id: &str) -> &str {
    id.trim_start_matches("minecraft:")
}

/// The entries of an object whose keys must all be in `known`.
fn object<'a>(v: &'a Value, known: &[&str]) -> Read<Vec<(&'a str, &'a Value)>> {
    let map: &Map<String, Value> = v.as_object().ok_or_else(|| format!("expected an object: {v}"))?;
    match map.keys().find(|k| !known.contains(&bare(k))) {
        Some(k) => Err(format!("unknown condition {k}: {v}")),
        None => Ok(map.iter().map(|(k, v)| (bare(k), v)).collect()),
    }
}

fn text(v: &Value) -> Read<&str> {
    v.as_str().map(bare).ok_or_else(|| format!("expected text: {v}"))
}

fn flag(v: &Value) -> Read<bool> {
    v.as_bool().ok_or_else(|| format!("expected true or false: {v}"))
}

fn list<T>(v: &Value, read: impl Fn(&Value) -> Read<T>) -> Read<Vec<T>> {
    v.as_array().ok_or_else(|| format!("expected a list: {v}"))?.iter().map(read).collect()
}

/// An id, a list of them or a `#tag`, spelled out.
fn ids(packs: Option<&Active>, kind: &str, v: &Value) -> Read<Vec<String>> {
    if v.is_array() {
        return list(v, |v| Ok(text(v)?.to_string()));
    }
    let id = text(v)?;
    match id.strip_prefix('#') {
        Some(tag) => advancement::tag_in(packs, kind, tag).ok_or_else(|| format!("unknown {kind} tag {tag}")),
        None => Ok(vec![id.to_string()]),
    }
}

fn range(v: &Value) -> Read<Range> {
    if let Some(n) = v.as_f64() {
        return Ok(Range { min: n, max: n });
    }
    let mut out = Range::ANY;
    for (k, v) in object(v, &["min", "max"])? {
        let n = v.as_f64().ok_or_else(|| format!("expected a number: {v}"))?;
        *(if k == "min" { &mut out.min } else { &mut out.max }) = n;
    }
    Ok(out)
}

fn distance(v: &Value) -> Read<Distance> {
    let mut out = Distance { y: Range::ANY, horizontal: Range::ANY, absolute: Range::ANY };
    for (k, v) in object(v, &["y", "horizontal", "absolute"])? {
        match k {
            "y" => out.y = range(v)?,
            "horizontal" => out.horizontal = range(v)?,
            _ => out.absolute = range(v)?,
        }
    }
    Ok(out)
}

fn dimension(v: &Value) -> Read<Dimension> {
    let id = text(v)?;
    Dimension::from_id(id).ok_or_else(|| format!("unknown dimension {id}"))
}

fn items(packs: Option<&Active>, v: &Value) -> Read<Items> {
    let mut out = Items::default();
    for (k, v) in object(v, &["items", "predicates", "components"])? {
        match k {
            "items" => out.ids = Some(ids(packs, "item", v)?),
            "predicates" => {
                for (k, v) in object(v, &["enchantments", "jukebox_playable"])? {
                    if k == "jukebox_playable" {
                        object(v, &[])?;
                        out.jukebox = true;
                        continue;
                    }
                    let [one] = v.as_array().map_or(&[][..], Vec::as_slice) else {
                        return Err(format!("expected one enchantment: {v}"));
                    };
                    let (mut which, mut least) = (None, 1);
                    for (k, v) in object(one, &["enchantments", "levels"])? {
                        if k == "enchantments" {
                            which = Enchantment::from_name(text(v)?);
                        } else {
                            let levels = range(v)?;
                            if levels.max != f64::INFINITY {
                                return Err(format!("unknown enchantment levels {v}"));
                            }
                            least = levels.min as u8;
                        }
                    }
                    out.enchantment = Some((which.ok_or_else(|| format!("unknown enchantment {v}"))?, least));
                }
            }
            _ => {
                for (k, v) in object(v, &["damage", "banner_patterns", "item_name"])? {
                    match k {
                        "damage" => out.damage = Some(v.as_u64().ok_or("damage")? as u16),
                        // Only the raid's banner has these patterns and this name.
                        "item_name" if text(&v["translate"])? == "block.minecraft.ominous_banner" => out.ominous = true,
                        "banner_patterns" if v.as_array().is_some_and(|l| l.len() == 8) => out.ominous = true,
                        _ => return Err(format!("unknown component {k}: {v}")),
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Every registered state's Java block id (empty for VoxelCraft's own).
fn state_ids() -> &'static [&'static str] {
    static IDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    IDS.get_or_init(|| {
        crate::mods::content::seal();
        let names = crate::java_registry::registry_names()["blocks"].as_object().expect("blocks");
        let by_name =
            crate::java_registry::state_java_ids(names.iter().map(|(id, n)| (bare(id), n.as_str().unwrap_or(""))));
        let interned: std::collections::HashMap<&str, &'static str> =
            names.keys().map(|id| (bare(id), bare(id))).collect();
        (0..STATE_CAPACITY)
            .map(|i| {
                // v1.13 Track 8: a mod's block has its whole id.
                if let Some(t) = crate::mods::content::block_type(Block(i as u16)) {
                    return t.id;
                }
                by_name.get(Block(i as u16).name()).and_then(|id| interned.get(id.as_str()).copied()).unwrap_or("")
            })
            .collect()
    })
}

fn blocks(packs: Option<&Active>, v: &Value) -> Read<Blocks> {
    let ids = ids(packs, "block", v)?;
    let java = state_ids();
    for id in &ids {
        if !java.contains(&id.as_str()) {
            return Err(format!("no block state is {id}"));
        }
    }
    Ok((0..STATE_CAPACITY).filter(|&i| ids.iter().any(|id| id == java[i])).map(|i| i as u16).collect())
}

/// `StatePropertiesPredicate`, for the properties the data names.
fn has_property(b: Block, name: &str, value: &str) -> Read<bool> {
    use crate::world::redstone_blocks::{Component, component};
    let b = if name == "waterlogged" { b } else { b.canonical() };
    let axis = |a: u16| ["y", "x", "z"][a as usize % 3] == value;
    let is = |v: bool| value == if v { "true" } else { "false" };
    Ok(match name {
        "waterlogged" => is(b.is_waterlogged()),
        "lit" => crate::world::copper::bulb(b).is_some_and(|(_, lit, _)| is(lit)),
        "ominous" => crate::world::trial::vault(b).is_some_and(|(_, _, ominous)| is(ominous)),
        "charges" => crate::world::utilities::anchor_charges(b).is_some_and(|n| n.to_string() == value),
        "creaking_heart_state" => crate::world::creaking::heart(b).is_some_and(|(_, state, _)| {
            use crate::world::creaking::Activity;
            match state {
                Activity::Uprooted => value == "uprooted",
                Activity::Dormant => value == "dormant",
                Activity::Awake => value == "awake",
            }
        }),
        "axis" => match crate::world::creaking::heart(b) {
            Some((a, ..)) => axis(a),
            None => crate::world::wood::axis(b).is_some_and(axis),
        },
        // Java's comparator faces its input, VoxelCraft's its output.
        "facing" => match component(b) {
            Some(Component::Comparator { facing, .. }) => {
                let toward = match value {
                    "north" => IVec3::NEG_Z,
                    "south" => IVec3::Z,
                    "west" => IVec3::NEG_X,
                    "east" => IVec3::X,
                    _ => return Err(format!("unknown direction {value}")),
                };
                facing.offset() == -toward
            }
            _ => false,
        },
        _ => return Err(format!("unknown block property {name}")),
    })
}

/// `BlockPredicate`: `blocks`, narrowed to the states with `state`.
fn block_states(packs: Option<&Active>, which: Option<&Value>, state: Option<&Value>) -> Read<Blocks> {
    let mut out = blocks(packs, which.ok_or("a block predicate without blocks")?)?;
    for (name, value) in state
        .map_or(Ok(None), |s| s.as_object().map(Some).ok_or("block state"))
        .map_or_else(|e: &str| Err(e.to_string()), |m| Ok(m.into_iter().flatten()))?
    {
        let value = text(value)?;
        // Every state is asked, so an unknown property is found here.
        has_property(Block::STONE, name, value)?;
        out.retain(|&id| has_property(Block(id), name, value) == Ok(true));
        if out.is_empty() {
            return Err(format!("no state of {which:?} has {name}={value}"));
        }
    }
    Ok(out)
}

fn place(packs: Option<&Active>, v: &Value) -> Read<Place> {
    match text(&v["type"])? {
        "all_of" => {
            object(v, &["type", "terms"])?;
            Ok(Place::All(list(&v["terms"], |v| place(packs, v))?))
        }
        "any_of" => {
            object(v, &["type", "terms"])?;
            Ok(Place::Any(list(&v["terms"], |v| place(packs, v))?))
        }
        "match_tool" => {
            object(v, &["type", "predicate"])?;
            Ok(Place::Tool(items(packs, &v["predicate"])?))
        }
        "match_block" => {
            object(v, &["type", "blocks", "state"])?;
            Ok(Place::Block(IVec3::ZERO, block_states(packs, v.get("blocks"), v.get("state"))?))
        }
        "location_check" => {
            object(v, &["type", "predicate", "offsetX", "offsetY", "offsetZ"])?;
            let offset = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
            let offset = IVec3::new(offset("offsetX"), offset("offsetY"), offset("offsetZ"));
            let mut all = Vec::new();
            for (k, v) in object(&v["predicate"], &["block", "biomes", "smokey"])? {
                all.push(match k {
                    "block" => {
                        object(v, &["blocks", "state"])?;
                        Place::Block(offset, block_states(packs, v.get("blocks"), v.get("state"))?)
                    }
                    "biomes" => Place::Biome(text(v)?.to_string()),
                    _ => Place::Smokey(flag(v)?),
                });
            }
            Ok(Place::All(all))
        }
        kind => Err(format!("unknown location condition {kind}")),
    }
}

/// A loot condition about one entity.
fn test(packs: Option<&Active>, v: &Value) -> Read<Test> {
    match text(&v["type"])? {
        "any_of" => {
            object(v, &["type", "terms"])?;
            Ok(Test::Any(list(&v["terms"], |v| test(packs, v))?))
        }
        "inverted" => {
            object(v, &["type", "term"])?;
            Ok(Test::Not(Box::new(test(packs, &v["term"])?)))
        }
        "entity_properties" => {
            object(v, &["type", "entity", "predicate"])?;
            if text(&v["entity"])? != "this" {
                return Err(format!("unknown entity {}", v["entity"]));
            }
            entity(packs, &v["predicate"])
        }
        kind => Err(format!("unknown entity condition {kind}")),
    }
}

/// `EntityPredicate`.
fn entity(packs: Option<&Active>, v: &Value) -> Read<Test> {
    const KNOWN: &[&str] = &[
        "entity_type",
        "flags",
        "location",
        "distance",
        "equipment",
        "components",
        "vehicle",
        "stepping_on",
        "type_specific/player",
        "type_specific/lightning",
    ];
    let only_kind = |v: &Value| -> Read<Vec<String>> {
        object(v, &["entity_type"])?;
        ids(packs, "entity_type", v.as_object().and_then(|m| m.values().next()).ok_or("an empty entity type")?)
    };
    let mut all = Vec::new();
    for (k, v) in object(v, KNOWN)? {
        match k {
            "entity_type" => all.push(Test::Kind(ids(packs, "entity_type", v)?)),
            "flags" => {
                for (_, v) in object(v, &["is_baby"])? {
                    all.push(Test::Baby(flag(v)?));
                }
            }
            "location" => {
                for (k, v) in object(v, &["biomes", "dimension", "structures", "position"])? {
                    all.push(match k {
                        "biomes" => Test::Biome(text(v)?.to_string()),
                        "dimension" => Test::Dimension(dimension(v)?),
                        "structures" => Test::Structure(match text(v)? {
                            "fortress" => Structure::Fortress,
                            "bastion_remnant" => Structure::Bastion,
                            "stronghold" => Structure::Stronghold,
                            "end_city" => Structure::EndCity,
                            "trial_chambers" => Structure::TrialChambers,
                            id => return Err(format!("unknown structure {id}")),
                        }),
                        _ => Test::Y(height(v)?),
                    });
                }
            }
            "distance" => all.push(Test::Distance(distance(v)?)),
            "equipment" => {
                for (k, v) in object(v, &["head", "chest", "legs", "feet", "body"])? {
                    let gear = match k {
                        "head" => Gear::Armor(0),
                        "chest" => Gear::Armor(1),
                        "legs" => Gear::Armor(2),
                        "feet" => Gear::Armor(3),
                        _ => Gear::Body,
                    };
                    all.push(Test::Gear(gear, items(packs, v)?));
                }
            }
            "components" => {
                for (k, v) in object(v, &["frog/variant", "cat/variant", "wolf/variant"])? {
                    let kind = match k {
                        "frog/variant" => "frog",
                        "cat/variant" => "cat",
                        _ => "wolf",
                    };
                    all.push(Test::Variant(kind, text(v)?.to_string()));
                }
            }
            "vehicle" => {
                let (mut kind, mut passenger) = (Vec::new(), None);
                for (k, v) in object(v, &["entity_type", "passenger"])? {
                    if k == "passenger" {
                        passenger = Some(only_kind(v)?);
                    } else {
                        kind = ids(packs, "entity_type", v)?;
                    }
                }
                all.push(Test::Vehicle { kind, passenger });
            }
            "stepping_on" => {
                object(v, &["block"])?;
                object(&v["block"], &["blocks"])?;
                all.push(Test::SteppingOn(blocks(packs, &v["block"]["blocks"])?));
            }
            "type_specific/player" => {
                for (_, v) in object(v, &["looking_at"])? {
                    all.push(Test::LookingAt(only_kind(v)?));
                }
            }
            _ => {
                for (_, v) in object(v, &["blocks_set_on_fire"])? {
                    all.push(Test::Fires(v.as_u64().ok_or("blocks_set_on_fire")? as u32));
                }
            }
        }
    }
    Ok(Test::All(all))
}

/// `position: {y}`.
fn height(v: &Value) -> Read<Range> {
    object(v, &["y"])?;
    range(&v["y"])
}

fn blow(packs: Option<&Active>, v: &Value) -> Read<BlowTest> {
    let mut out = BlowTest::default();
    for (k, v) in object(v, &["direct_entity", "tags"])? {
        if k == "direct_entity" {
            for (k, v) in object(v, &["entity_type", "equipment"])? {
                if k == "entity_type" {
                    out.direct = Some(ids(packs, "entity_type", v)?);
                } else {
                    object(v, &["mainhand"])?;
                    out.weapon = Some(items(packs, &v["mainhand"])?);
                }
            }
            continue;
        }
        out.tags = list(v, |v| {
            object(v, &["id", "expected"])?;
            let tag =
                Value::String(format!("#{}", text(&v["id"])?.trim_start_matches('#').trim_start_matches("minecraft:")));
            Ok((ids(packs, "damage_type", &tag)?, flag(&v["expected"])?))
        })?;
    }
    Ok(out)
}

fn condition(packs: Option<&Active>, trigger: Trigger, key: &str, v: &Value) -> Read<Condition> {
    if key != "player" && !trigger.fields().contains(&key) {
        return Err(format!("unknown condition {key}"));
    }
    Ok(match key {
        "player" => Condition::Player(test(packs, v)?),
        "entity" | "child" | "source" | "cause" | "projectile" | "bystander" => Condition::Entity(test(packs, v)?),
        "parent" | "lightning" => Condition::Other(0, test(packs, v)?),
        "partner" => Condition::Other(1, test(packs, v)?),
        "victims" => Condition::Victims(list(v, |v| test(packs, v))?),
        "unique_entity_types" => Condition::UniqueTypes(v.as_u64().ok_or("unique_entity_types")? as usize),
        "item" | "fired_from_weapon" => Condition::Item(items(packs, v)?),
        "items" => Condition::Inventory(list(v, |v| items(packs, v))?),
        "ingredients" => Condition::Ingredients(list(v, |v| items(packs, v))?),
        "blocks" => Condition::Blocks(blocks(packs, v)?),
        "location" => Condition::Place(place(packs, v)?),
        "loot_tables" | "recipes" => Condition::Id(ids(packs, key, v)?),
        // v1.7 Track 1: `RecipeUnlockedTrigger`'s one recipe.
        "recipe" => Condition::Id(vec![text(v)?.to_string()]),
        "num_bees_inside" | "level" | "signal_strength" | "count" => Condition::Count(match key {
            // `SpearMobsTrigger`: at least that many.
            "count" => Range { min: range(v)?.min, max: f64::INFINITY },
            _ => range(v)?,
        }),
        "killing_blow" => Condition::Blow(blow(packs, v)?),
        "damage" => {
            let (mut source, mut blocked, mut dealt) = (None, None, Range::ANY);
            for (k, v) in object(v, &["type", "blocked", "dealt"])? {
                match k {
                    "type" => source = Some(blow(packs, v)?),
                    "blocked" => blocked = Some(flag(v)?),
                    _ => dealt = range(v)?,
                }
            }
            Condition::Hit { blow: source, blocked, dealt }
        }
        "distance" => Condition::Distance(distance(v)?),
        "start_position" => {
            object(v, &["position"])?;
            Condition::StartY(height(&v["position"])?)
        }
        "effects" => Condition::Effects(
            v.as_object()
                .ok_or("effects")?
                .iter()
                .map(|(id, v)| {
                    object(v, &[])?;
                    Effect::from_id(id).ok_or_else(|| format!("unknown effect {id}"))
                })
                .collect::<Read<_>>()?,
        ),
        "to" => Condition::To(dimension(v)?),
        _ => return Err(format!("unread condition {key}")),
    })
}

#[derive(Default)]
pub(crate) struct Rules(OnceLock<Vec<Vec<Rule>>>);

/// Every criterion, by trigger, for the current advancement tree. A data
/// pack's criterion this game can't check (a trigger or condition it
/// doesn't read) is logged and never granted; the built-in tree's must all
/// read.
fn rules<'a>(packs: Option<&'a Active>, tree: &advancement::Table) -> &'a [Vec<Rule>] {
    static BUILTIN: OnceLock<Vec<Vec<Rule>>> = OnceLock::new();
    let cache = packs.map_or(&BUILTIN, |a| &a.rules.0);
    cache.get_or_init(|| {
        let (rules, problems) = read_rules(packs, tree);
        if !problems.is_empty() {
            if packs.is_some() {
                for p in &problems {
                    log::error!("Advancement criterion VoxelCraft can't check, never granted: {p}");
                }
            } else {
                panic!("advancement criteria: {}", problems.join("; "));
            }
        }
        rules
    })
}

fn read_rules(packs: Option<&Active>, tree: &advancement::Table) -> (Vec<Vec<Rule>>, Vec<String>) {
    let mut out: Vec<Vec<Rule>> = Trigger::ALL.iter().map(|_| Vec::new()).collect();
    let mut problems = Vec::new();
    for (i, a) in tree.iter().enumerate() {
        for (criterion, c) in a.criteria.iter().enumerate() {
            let what = |e: String| format!("{}, {}: {e}", a.key, c.name);
            // `ImpossibleTrigger` (`recipes/root`): never granted, by design.
            if c.trigger == "impossible" {
                continue;
            }
            let Some(trigger) = Trigger::ALL.iter().copied().find(|t| t.id() == c.trigger) else {
                problems.push(what(format!("unknown trigger {}", c.trigger)));
                continue;
            };
            let conditions = c
                .conditions
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| condition(packs, trigger, bare(k), v))
                .collect::<Read<_>>();
            match conditions {
                Ok(conditions) => {
                    out[trigger as usize].push(Rule { id: AdvancementId(i as u16), criterion, conditions })
                }
                Err(e) => problems.push(what(e)),
            }
        }
    }
    (out, problems)
}

// ---------------------------------------------------------------------------
// Matching

/// Whether `id` (Java's) and `name` (perhaps with spaces) are the same.
fn same(id: &str, name: &str) -> bool {
    id.len() == name.len() && id.bytes().zip(name.bytes()).all(|(a, b)| a == b || a == b'_' && b == b' ')
}

fn among(ids: &[String], name: &str) -> bool {
    ids.iter().any(|id| same(id, name))
}

impl Items {
    fn holds(&self, stack: &Stack) -> bool {
        self.ids.as_ref().is_none_or(|ids| {
            // A loaded crossbow is an item of its own here.
            if stack.item == crate::item::Item::CHARGED_CROSSBOW {
                return among(ids, "crossbow");
            }
            among(ids, &crate::content::advanced_tooltip::java_id(stack))
        }) && self.enchantment.is_none_or(|(e, least)| stack.active_enchants().level(e) >= least)
            && (!self.jukebox || crate::world::jukebox::song_of(stack.item).is_some())
            && self.damage.is_none_or(|d| stack.damage == d)
            && (!self.ominous || crate::content::banner_patterns::is_ominous(stack))
    }
}

impl BlowTest {
    fn holds(&self, b: &Blow) -> bool {
        self.direct.as_ref().is_none_or(|ids| among(ids, b.direct))
            && self.weapon.as_ref().is_none_or(|w| b.weapon.as_ref().is_some_and(|s| w.holds(s)))
            && self.tags.iter().all(|(types, expected)| among(types, b.damage) == *expected)
    }
}

/// Matches each of `tests` with a different one of `things`, in order
/// (`Iterator.remove` in Java's triggers).
fn each<T, S>(tests: &[T], things: &[S], holds: impl Fn(&T, &S) -> bool) -> bool {
    let mut left: Vec<&S> = things.iter().collect();
    tests.iter().all(|t| left.iter().position(|s| holds(t, s)).map(|i| left.remove(i)).is_some())
}

/// Who a [`Test`] is about.
#[derive(Clone, Copy)]
enum Who<'a> {
    Player,
    Entity(&'a Subject),
}

/// The player and the level around them.
struct View<'a> {
    me: &'a PlayerSession,
    world: &'a World,
    entities: &'a Entities,
    biome: OnceCell<&'static str>,
}

/// The Java id of the biome at `p`.
fn biome_at(world: &World, p: IVec3) -> &'static str {
    match world.generator.shape {
        Dimension::Nether => world.generator.nether_biome_at(p).map_or("", |b| b.name()),
        Dimension::Overworld | Dimension::Custom(_) => world.biome_at(p).name(),
        // No criterion names an End biome.
        Dimension::End => "",
    }
}

fn in_structure(world: &World, s: Structure, p: IVec3) -> bool {
    let g = &world.generator;
    let at = p.as_dvec3().as_ivec3();
    let column = glam::IVec2::new(at.x, at.z);
    match s {
        Structure::Fortress => g.in_fortress(p),
        Structure::Bastion => g.bastions_near(p, 0).iter().any(|b| b.pieces.iter().any(|q| q.bounds.contains(p))),
        Structure::TrialChambers => g.trial_chambers.holds(g, p),
        Structure::Stronghold => {
            g.shape == Dimension::Overworld
                && g.strongholds
                    .near(&**g, column, column)
                    .iter()
                    .any(|s| s.pieces.iter().any(|q| q.bounds.contains(p)))
        }
        Structure::EndCity => {
            g.end_cities_near(column, column).iter().any(|c| c.pieces.iter().any(|q| q.bounds.contains(p)))
        }
    }
}

/// The types of what `id` is and of its riders.
fn vehicle(entities: &Entities, id: u32) -> Option<(String, Vec<&'static str>)> {
    use crate::entity::mounts::MOB_VEHICLE;
    let kind = if id & MOB_VEHICLE != 0 {
        entities.mobs.iter().find(|m| m.uid == id & !MOB_VEHICLE)?.kind.name().to_string()
    } else {
        // Boats share their item's id.
        crate::content::advanced_tooltip::java_id(&Stack::new(entities.cart(id)?.kind.item(), 1))
    };
    Some((kind, entities.mobs.iter().filter(|m| m.riding == Some(id)).map(|m| m.kind.name()).collect()))
}

/// `PlayerPredicate`'s `looking_at`: the first entity within 100 blocks along
/// the look, in sight.
fn looking_at(v: &View) -> Option<&'static str> {
    const REACH: f64 = 100.0;
    let (eye, dir) = (v.me.player.eye(), v.me.player.forward().as_dvec3());
    let clear = |to: DVec3| {
        let d = to - eye;
        v.world.raycast(eye, d.normalize_or_zero(), d.length()).is_none()
    };
    if let Some((hit, t)) = v.entities.fight_raycast(eye, dir, REACH) {
        return (hit.is_dragon() && clear(eye + dir * t)).then_some("ender dragon");
    }
    let (i, _) = v.entities.raycast(eye, dir, REACH)?;
    let m = &v.entities.mobs[i];
    clear(m.look_eye()).then(|| m.kind.name())
}

impl View<'_> {
    fn test(&self, t: &Test, who: Who) -> bool {
        let cell = || self.me.player.pos.floor().as_ivec3();
        match (t, who) {
            (Test::All(l), _) => l.iter().all(|t| self.test(t, who)),
            (Test::Any(l), _) => l.iter().any(|t| self.test(t, who)),
            (Test::Not(t), _) => !self.test(t, who),
            (Test::Kind(ids), Who::Player) => among(ids, "player"),
            (Test::Kind(ids), Who::Entity(e)) => among(ids, e.kind),
            (Test::Baby(b), Who::Entity(e)) => e.baby == *b,
            (Test::Baby(b), Who::Player) => !b,
            (Test::Biome(id), Who::Player) => self.biome.get_or_init(|| biome_at(self.world, cell())) == id,
            (Test::Biome(id), Who::Entity(e)) => biome_at(self.world, e.pos.floor().as_ivec3()) == id,
            (Test::Dimension(d), Who::Player) => self.world.generator.dimension == *d,
            (Test::Dimension(d), Who::Entity(e)) => e.dimension == *d,
            (Test::Structure(s), Who::Player) => in_structure(self.world, *s, cell()),
            (Test::Structure(s), Who::Entity(e)) => in_structure(self.world, *s, e.pos.floor().as_ivec3()),
            (Test::Y(r), Who::Player) => r.holds(self.me.player.pos.y),
            (Test::Y(r), Who::Entity(e)) => r.holds(e.pos.y),
            (Test::Distance(d), Who::Player) => d.holds(DVec3::ZERO, DVec3::ZERO),
            (Test::Distance(d), Who::Entity(e)) => d.holds(self.me.player.pos, e.pos),
            (Test::Gear(Gear::Armor(i), items), Who::Player) => {
                self.me.inventory.armor[*i].as_ref().is_some_and(|s| items.holds(s))
            }
            (Test::Gear(Gear::Armor(0), items), Who::Entity(e)) => e.head.as_ref().is_some_and(|s| items.holds(s)),
            (Test::Gear(Gear::Body, items), Who::Entity(e)) => e.body.as_ref().is_some_and(|s| items.holds(s)),
            (Test::Variant(kind, variant), Who::Entity(e)) => e.kind == *kind && e.variant == variant,
            (Test::Vehicle { kind, passenger }, Who::Player) => {
                self.me.player.vehicle.and_then(|id| vehicle(self.entities, id)).is_some_and(|(k, riders)| {
                    among(kind, &k) && passenger.as_ref().is_none_or(|p| riders.iter().any(|r| among(p, r)))
                })
            }
            (Test::SteppingOn(blocks), Who::Player) => {
                let p = &self.me.player;
                p.on_ground
                    && self
                        .world
                        .get_block((p.pos - DVec3::Y * 1.0e-5).floor().as_ivec3())
                        .is_some_and(|b| blocks.contains(&b.0))
            }
            (Test::LookingAt(ids), Who::Player) => looking_at(self).is_some_and(|k| among(ids, k)),
            (Test::Fires(n), Who::Entity(e)) => e.fires == *n,
            // The rest is never asked of that side; a test reads every
            // criterion against the sides its trigger gives.
            (
                Test::Gear(..)
                | Test::Variant(..)
                | Test::Vehicle { .. }
                | Test::SteppingOn(_)
                | Test::LookingAt(_)
                | Test::Fires(_),
                _,
            ) => false,
        }
    }

    fn place(&self, t: &Place, f: &Fact) -> bool {
        let Some((cell, state)) = f.at else { return false };
        match t {
            Place::All(l) => l.iter().all(|t| self.place(t, f)),
            Place::Any(l) => l.iter().any(|t| self.place(t, f)),
            Place::Block(offset, blocks) => {
                let there = if *offset == IVec3::ZERO { Some(state) } else { self.world.get_block(cell + *offset) };
                there.is_some_and(|b| blocks.contains(&b.0))
            }
            Place::Biome(id) => biome_at(self.world, cell) == id,
            Place::Smokey(s) => self.world.hive_smoked(cell) == *s,
            Place::Tool(items) => f.item.as_ref().is_some_and(|s| items.holds(s)),
        }
    }

    fn holds(&self, c: &Condition, f: &Fact) -> bool {
        match c {
            Condition::Player(t) => self.test(t, Who::Player),
            Condition::Entity(t) => f.entity.as_ref().is_some_and(|e| self.test(t, Who::Entity(e))),
            Condition::Other(i, t) => f.others.get(*i).is_some_and(|e| self.test(t, Who::Entity(e))),
            Condition::Victims(l) => each(l, &f.others, |t, e| self.test(t, Who::Entity(e))),
            Condition::UniqueTypes(n) => {
                let mut kinds: Vec<&str> = f.others.iter().map(|e| e.kind).collect();
                kinds.sort_unstable();
                kinds.dedup();
                kinds.len() == *n
            }
            Condition::Item(items) => f.item.as_ref().is_some_and(|s| items.holds(s)),
            Condition::Inventory(l) => match &l[..] {
                [one] => f.item.as_ref().is_some_and(|s| one.holds(s)),
                _ => {
                    let inv = &self.me.inventory;
                    let all = || inv.slots.iter().chain(&inv.armor).chain([&inv.offhand]).flatten();
                    l.iter().all(|t| all().any(|s| t.holds(s)))
                }
            },
            Condition::Ingredients(l) => each(l, &f.items, Items::holds),
            Condition::Blocks(blocks) => f.at.is_some_and(|(_, b)| blocks.contains(&b.0)),
            Condition::Place(t) => self.place(t, f),
            Condition::Id(ids) => ids.contains(&f.id),
            Condition::Count(r) => r.holds(f64::from(f.count)),
            Condition::Blow(t) => f.blow.as_ref().is_some_and(|b| t.holds(b)),
            Condition::Hit { blow, blocked, dealt } => f.blow.as_ref().is_some_and(|b| {
                blow.as_ref().is_none_or(|t| t.holds(b))
                    && blocked.is_none_or(|x| x == b.blocked)
                    && dealt.holds(f64::from(b.dealt))
            }),
            Condition::Distance(d) => f.from.is_some_and(|from| d.holds(from, self.me.player.pos)),
            Condition::StartY(r) => f.from.is_some_and(|from| r.holds(from.y)),
            Condition::Effects(l) => l.iter().all(|&e| self.me.vitals.effects.has(e)),
            Condition::To(d) => f.dimension == Some(*d),
        }
    }
}

/// What a held item's use was on, before it.
pub(super) struct BeforeUse {
    pub stack: Option<Stack>,
    /// Its index and how it was.
    pub mob: Option<(usize, Subject)>,
    pub block: Option<(IVec3, Block)>,
}

/// What the triggers remember between ticks.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    ticks: u32,
    /// The rules still to earn, by trigger, for `revision` of the progress.
    open: Option<(u32, Vec<Vec<u16>>)>,
    /// A reload can change rule indices even when progress is identical.
    packs: u64,
    /// The dimension and body last seen, and where it last was.
    body: Option<(Dimension, u32, DVec3)>,
    /// `ServerPlayer.levitationStartPos`.
    levitation: Option<DVec3>,
    /// `startingToFallPosition`.
    fall: Option<DVec3>,
    /// `enteredLavaOnVehiclePosition`.
    lava: Option<DVec3>,
    /// `currentExplosionImpactPos` and `currentExplosionCause`.
    explosion: Option<(DVec3, &'static str)>,
    /// `enteredNetherPosition`. Saved.
    pub nether_from: Option<DVec3>,
    effects: Vec<(Effect, u8, u32)>,
    /// The bed slept in.
    bed: Option<IVec3>,
}

impl Watch {
    /// `x,y,z`, as `nether_from` is saved.
    pub fn nether_from_to_string(&self) -> Option<String> {
        self.nether_from.map(|p| format!("{},{},{}", p.x, p.y, p.z))
    }

    pub fn load_nether_from(&mut self, text: &str) {
        let v: Vec<f64> =
            text.split(',').filter_map(|n| n.trim().parse().ok()).filter(|n: &f64| n.is_finite()).collect();
        self.nether_from = <[f64; 3]>::try_from(v).ok().map(DVec3::from_array);
    }
}

impl PlayerSession {
    /// `ServerPlayer.setIgnoreFallDamageFromCurrentImpulse`'s caller,
    /// `onExplosionHit`: a blast by `cause` pushed this player.
    pub fn blown_by(&mut self, cause: &'static str) {
        self.watch.explosion = Some((self.player.pos, cause));
    }

    /// Whether an open criterion has this trigger, for callers on hot paths.
    pub fn wants(&self, t: Trigger) -> bool {
        // Keep the first events after reload until the next tick rebuilds
        // the list. The previous install may have had no such criterion.
        self.watch.open.as_ref().is_none_or(|(_, open)| !open[t as usize].is_empty())
            || active::changed_since(self.watch.packs)
    }

    /// The triggers of one use of a held item: `PLACED_BLOCK`,
    /// `ITEM_USED_ON_BLOCK`, `FILLED_BUCKET`, `PLAYER_INTERACTED_WITH_ENTITY`,
    /// `PLAYER_SHEARED_EQUIPMENT` and a boost's `ITEM_DURABILITY_CHANGED`.
    pub(super) fn report_use(&mut self, before: &BeforeUse, used: Used, world: &World, entities: &Entities) {
        let on = match used {
            Used::Placed(Outcome::Placed { cell, block, .. }) => {
                let at = world.get_block(cell).map(|b| (cell, b));
                // BlockItem.place skips PLACED_BLOCK when onPlace already
                // consumed the head. The golem reports SUMMONED_ENTITY.
                if crate::world::pumpkin_blocks::is_head(block) && at.is_none_or(|(_, b)| b.base() != block.base()) {
                    return;
                }
                self.record(Fact { at, item: before.stack, ..Trigger::PlacedBlock.fact() });
                return;
            }
            Used::Boosted => {
                if let Some(stack) = before.stack.filter(|_| !self.mode.is_creative()) {
                    self.record(Trigger::ItemDurabilityChanged.item(stack));
                }
                return;
            }
            Used::Bucket(bucket::Effect::Filled { .. }) => return,
            Used::Waxed { cell } | Used::Scraped { cell, .. } => {
                // `HoneycombItem` and `BlockTransformer` also fire before the change.
                let item = before.stack;
                self.record(Fact { at: before.block, item, ..Trigger::ItemUsedOnBlock.fact() });
                cell
            }
            Used::Vault { cell, unlocked: true, .. }
            | Used::Harvested { cell }
            | Used::CompassLocked { cell }
            | Used::DebugStick { cell, .. }
            | Used::SignInked { cell, .. }
            | Used::Jukebox { cell, inserted: true }
            | Used::Utility { cell, effect: Utility::AnchorCharged } => cell,
            Used::Animal
            | Used::Mob
            | Used::Sheep { .. }
            | Used::Mounted(_)
            | Used::Bucket(bucket::Effect::Creature) => {
                let Some((i, was)) = &before.mob else { return };
                let now = entities.mobs.get(*i).filter(|m| m.kind.name() == was.kind).map(|m| m.subject());
                let emptied = before.stack.is_some_and(|s| matches!(s.item, Item::BUCKET | Item::WATER_BUCKET));
                let kind = MobKind::from_name(was.kind);
                if emptied && let Some(full) = kind.and_then(crate::entity::aquatic::bucket_item) {
                    self.record(Trigger::FilledBucket.item(Stack::new(full, 1)));
                }
                if let Some(armor) = was.body
                    && before.stack.is_some_and(|s| s.item == Item::SHEARS)
                    && now.as_ref().is_some_and(|m| m.body.is_none())
                {
                    self.record(Fact { item: Some(armor), ..Trigger::PlayerShearedEquipment.entity(was.clone()) });
                }
                let entity = now.unwrap_or_else(|| was.clone());
                self.record(Fact { item: before.stack, ..Trigger::PlayerInteractedWithEntity.entity(entity) });
                return;
            }
            _ => return,
        };
        let at = world.get_block(on).map(|b| (on, b));
        self.record(Fact { at, item: before.stack, ..Trigger::ItemUsedOnBlock.fact() });
    }

    /// This tick's triggers: the events reported since the last, and what
    /// `ServerPlayer.tick` and `doTick` watch.
    pub(super) fn tick_advancements(&mut self, world: &World, entities: &Entities) {
        let (generation, packs) = active::versioned();
        let packs = packs.as_deref();
        let tree = advancement::tree_in(packs);
        let rules = rules(packs, tree);
        if self.watch.packs != generation
            || self.watch.open.as_ref().is_none_or(|(r, _)| *r != self.advancements.revision)
        {
            self.watch.packs = generation;
            let open = rules
                .iter()
                .map(|l| {
                    (0..l.len() as u16)
                        .filter(|&i| {
                            let r = &l[i as usize];
                            let name = &tree[r.id.0 as usize].criteria[r.criterion].name;
                            !self.advancements.is_done_in(tree, r.id) && !self.advancements.has(r.id, name)
                        })
                        .collect()
                })
                .collect();
            self.watch.open = Some((self.advancements.revision, open));
        }
        self.watch(world, entities);
        let open = &self.watch.open.as_ref().unwrap().1;
        let mut earned: Vec<&Rule> = Vec::new();
        let view = View { me: self, world, entities, biome: OnceCell::new() };
        for event in &self.events {
            let PlayerEvent::Trigger(fact) = event else { continue };
            let rules = &rules[fact.trigger as usize];
            for rule in open[fact.trigger as usize].iter().map(|&i| &rules[i as usize]) {
                if rule.conditions.iter().all(|c| view.holds(c, fact)) {
                    earned.push(rule);
                }
            }
        }
        if !earned.is_empty() {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            for rule in earned {
                let a = &tree[rule.id.0 as usize];
                // `registerListeners`: a done advancement hears nothing more.
                if !self.advancements.is_done_in(tree, rule.id) {
                    self.advancements.grant_in(tree, rule.id, &a.criteria[rule.criterion].name, now);
                }
            }
        }
        self.reward_advancements_in(tree);
    }

    /// `AdvancementRewards.grant`: the experience of what was just
    /// completed, and (v1.7 Track 1) its recipes; the loot and function
    /// wait for the game ([`advancement::Progress::take_deferred`]).
    pub fn reward_advancements(&mut self) {
        self.reward_advancements_in(&advancement::all());
    }

    fn reward_advancements_in(&mut self, tree: &advancement::Table) {
        let reward = self.advancements.take_experience();
        if reward > 0 {
            self.vitals.xp.add_points(i64::from(reward));
        }
        for id in self.advancements.take_rewards() {
            let rewards = &tree[id.0 as usize].rewards;
            if rewards.needs_server() {
                self.advancements.defer_in(tree, id);
            }
            if !rewards.recipes.is_empty() {
                self.recipe_book.unlock_names(&rewards.recipes);
            }
        }
    }

    /// Records the triggers that follow from this tick's state.
    fn watch(&mut self, world: &World, entities: &Entities) {
        let dimension = world.generator.dimension;
        let pos = self.player.pos;
        self.watch.ticks = self.watch.ticks.wrapping_add(1);
        match self.watch.body.replace((dimension, self.respawns, pos)) {
            // `triggerDimensionChangeTriggers`; a respawn isn't a trip.
            Some((from, body, left)) if from != dimension && body == self.respawns => {
                self.record(Fact { dimension: Some(dimension), ..Trigger::ChangedDimension.fact() });
                if from == Dimension::Nether && dimension == Dimension::Overworld && self.watch.nether_from.is_some() {
                    self.record(Fact { from: self.watch.nether_from, ..Trigger::NetherTravel.fact() });
                }
                if dimension != Dimension::Nether {
                    self.watch.nether_from = None;
                } else if from == Dimension::Overworld {
                    self.watch.nether_from = Some(left);
                }
                self.watch.fall = None;
                self.watch.lava = None;
            }
            // `ServerPlayer.restoreFrom` keeps the blast and the Nether entry.
            Some((_, body, _)) if body != self.respawns => {
                (self.watch.levitation, self.watch.fall, self.watch.lava) = (None, None, None);
                self.watch.effects.clear();
            }
            _ => {}
        }
        if self.vitals.is_dead() {
            return;
        }
        if self.mode != GameMode::Spectator && dimension == Dimension::End {
            // `enter_block`: the data names End gateways only.
            let (lo, hi) = self.player.collision_shape().aabb(pos);
            let (lo, hi) = ((lo + 1.0e-5).floor().as_ivec3(), (hi - 1.0e-5).floor().as_ivec3());
            for y in lo.y..=hi.y {
                for (x, z) in (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z))) {
                    let p = IVec3::new(x, y, z);
                    if let Some(b) = world.get_block(p).filter(|&b| b == Block::END_GATEWAY) {
                        self.record(Fact { at: Some((p, b)), ..Trigger::EnterBlock.fact() });
                    }
                }
            }
        }
        if self.watch.ticks.is_multiple_of(LOCATION_TICKS) {
            self.record(Trigger::Location.fact());
        }
        // `HoneyBlock.maybeDoSlideAchievement`.
        if self.player.honey_sliding && world.maps.game_ticks.is_multiple_of(20) {
            let honey = Block::HONEY_BLOCK;
            self.record(Fact { at: Some((pos.floor().as_ivec3(), honey)), ..Trigger::SlideDownBlock.fact() });
        }
        // `ServerPlayer.startSleepInBed`, in a bed that sets the spawn.
        let bed = self.sleeping_bed();
        if bed != std::mem::replace(&mut self.watch.bed, bed)
            && let Some(block) = bed.and_then(|p| world.get_block(p))
            && crate::world::dismount::is_sleep_head(block)
            && dimension.can_respawn_at_bed(!block.is_bed(), world.sky_darken())
        {
            self.record(Trigger::SleptInBed.fact());
        }
        // `startRiding` tells everyone aboard, whoever boards; asking each
        // tick for what is aboard gives the same answer.
        if self.player.vehicle.is_some() && self.wants(Trigger::StartedRiding) {
            self.record(Trigger::StartedRiding.fact());
        }
        self.watch_effects();
        self.watch_falls(world, entities);
    }

    /// `onEffectAdded`, `onEffectUpdated` and `onEffectsRemoved`, and
    /// `LevitationTrigger` each tick.
    fn watch_effects(&mut self) {
        let active: Vec<_> = self.vitals.effects.iter().map(|e| (e.effect, e.amplifier, e.ticks)).collect();
        let before = std::mem::replace(&mut self.watch.effects, active);
        let active = &self.watch.effects;
        // An effect counts down by itself; anything else changed it.
        let same =
            |&(e, amp, ticks): &(Effect, u8, u32)| before.iter().any(|&(f, a, t)| f == e && a == amp && ticks <= t);
        if active.len() != before.len() || !active.iter().all(same) {
            self.record(Trigger::EffectsChanged.fact());
        }
        if !self.vitals.effects.has(Effect::Levitation) {
            self.watch.levitation = None;
        } else {
            let from = *self.watch.levitation.get_or_insert(self.player.pos);
            self.record(Fact { from: Some(from), ..Trigger::Levitation.fact() });
        }
    }

    /// `ServerPlayer.trackStartFallingPosition`,
    /// `trackEnteredOrExitedLavaOnVehicle` and `resetFallDistance`.
    fn watch_falls(&mut self, world: &World, entities: &Entities) {
        let pos = self.player.pos;
        let falling = self.vitals.fall_distance(pos.y) > 0.0;
        match self.watch.fall {
            None if falling => {
                self.watch.fall = Some(pos);
                // Only the first fall after an impact can qualify, even
                // when it begins below the impact (ServerPlayer).
                if let Some((impact, cause)) = self.watch.explosion.take()
                    && impact.y <= pos.y
                {
                    let cause = Subject::new(cause, impact);
                    self.record(Fact { from: Some(impact), ..Trigger::FallAfterExplosion.entity(cause) });
                }
            }
            Some(from) if !falling => {
                self.watch.fall = None;
                self.record(Fact { from: Some(from), ..Trigger::FallFromHeight.fact() });
            }
            _ => {}
        }
        let in_lava = self
            .player
            .vehicle
            .and_then(|id| entities.vehicle_pos(id))
            .is_some_and(|p| world.get_block(p.floor().as_ivec3()).is_some_and(Block::is_lava));
        match self.watch.lava {
            None if in_lava => self.watch.lava = Some(pos),
            Some(_) if !in_lava => self.watch.lava = None,
            Some(from) => self.record(Fact { from: Some(from), ..Trigger::RideEntityInLava.fact() }),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;
