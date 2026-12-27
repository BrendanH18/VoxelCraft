//! v1.6 Track 3: loot conditions, item modifiers, number providers and
//! loot tables from data pack JSON (`tests/fixtures/java/26.3/predicates.json`),
//! the `predicate=` selector option, `/execute if predicate`, `/item`,
//! `/loot`, `/random` and the world's random sequences across a save. See
//! `docs/verification/2026-12-06-v1.6-track-3-predicates-item-modifiers.md`.
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use glam::{DVec3, IVec3};
use serde_json::Value;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::data::CommandStorage;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::enchant::Enchantment;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::loot_data::table::Table;
use voxelcraft::loot_data::{
    BlockView, Condition, Ctx, DamageView, EntityView, Env, Function, NoEnv, Random, Registries,
};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::loot::{RandomSequences, Xoroshiro};
use voxelcraft::world::terrain::{Dimension, Generator};

fn fixture() -> &'static Value {
    static FIXTURE: OnceLock<Value> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        serde_json::from_str(include_str!("fixtures/java/26.3/predicates.json")).expect("the fixture parses")
    })
}

fn condition(name: &str) -> Condition {
    Condition::parse(&fixture()["conditions"][name]).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn function(name: &str) -> Function {
    Function::parse(&fixture()["functions"][name]).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The fixture's data pack files, as a pack loader hands them over.
fn registries() -> &'static Registries {
    static REGISTRIES: OnceLock<Registries> = OnceLock::new();
    REGISTRIES.get_or_init(|| {
        let files = |folder: &str| -> Vec<(String, Vec<u8>)> {
            fixture()[folder]
                .as_object()
                .unwrap()
                .iter()
                .map(|(id, v)| (id.clone(), serde_json::to_vec(v).unwrap()))
                .collect()
        };
        let mut tables = files("loot_table");
        // A data pack's override of the zombie's table.
        tables.push((
            "minecraft:entities/zombie".into(),
            br#"{"pools":[{"rolls":1,"condition":{"type":"minecraft:killed_by_player"},"entries":[{"type":"minecraft:item","name":"minecraft:emerald"}]}]}"#.to_vec(),
        ));
        let r = Registries::from_sources(&files("predicate"), &files("item_modifier"), &tables, &files("slot_source"));
        assert_eq!(r.errors, Vec::<String>::new());
        r
    })
}

/// A random that hands out the draws a test lists.
#[derive(Default)]
struct Script {
    floats: VecDeque<f32>,
    ints: VecDeque<u32>,
}

impl Script {
    fn floats(f: &[f32]) -> Self {
        Self { floats: f.iter().copied().collect(), ints: VecDeque::new() }
    }
    fn ints(i: &[u32]) -> Self {
        Self { floats: VecDeque::new(), ints: i.iter().copied().collect() }
    }
    fn used_up(&self) -> bool {
        self.floats.is_empty() && self.ints.is_empty()
    }
}

impl Random for Script {
    fn bounded(&mut self, n: u32) -> u32 {
        let i = self.ints.pop_front().expect("an int draw");
        assert!(i < n, "{i} drawn below {n}");
        i
    }
    fn boolean(&mut self) -> bool {
        false
    }
    fn float(&mut self) -> f32 {
        self.floats.pop_front().expect("a float draw")
    }
}

/// A world for conditions: a desert with sand at y 64, Ada's scores, rain,
/// a clock and a storage.
#[derive(Default)]
struct TestEnv {
    raining: bool,
    time: Option<i64>,
}

impl Env for TestEnv {
    fn block(&self, p: IVec3) -> Option<BlockView> {
        (p.y == 64).then(|| BlockView { id: "minecraft:sand".into(), properties: Vec::new() })
    }
    fn biome(&self, _p: IVec3) -> Option<String> {
        Some("minecraft:desert".into())
    }
    fn raining(&self) -> bool {
        self.raining
    }
    fn clock(&self, clock: &str) -> Option<i64> {
        (clock == "minecraft:overworld").then_some(self.time).flatten()
    }
    fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        match (holder, objective) {
            ("Ada", "kills") => Some(3),
            ("Ada", "deaths") => Some(0),
            ("Ada", "luck") => Some(5),
            _ => None,
        }
    }
    fn storage_number(&self, storage: &str, path: &str) -> Option<f64> {
        (storage == "test:data" && path == "speed").then_some(0.75)
    }
}

fn item(name: &str) -> Item {
    voxelcraft::loot_data::item_of(name).unwrap_or_else(|| panic!("{name}"))
}

fn enchanted(name: &str, e: Enchantment, level: u8) -> Stack {
    let mut s = Stack::new(item(name), 1);
    s.enchants.set(e, level);
    s
}

fn ada() -> EntityView {
    EntityView { kind: "minecraft:player".into(), holder: Some("Ada".into()), ..Default::default() }
}

/// Tests `name` with `rng`'s draws in a context `setup` fills.
fn holds<'a>(name: &str, rng: &'a mut Script, setup: impl FnOnce(&mut Ctx<'a>)) -> bool {
    static ENV: TestEnv = TestEnv { raining: true, time: Some(24_000 * 3 + 13_000) };
    let c = condition(name);
    let mut ctx = Ctx::new(&ENV, rng);
    ctx.registries = Some(registries());
    ctx.origin = Some(DVec3::new(0.5, 65.0, 0.5));
    setup(&mut ctx);
    c.test(&mut ctx)
}

fn plain(name: &str) -> bool {
    holds(name, &mut Script::default(), |_| {})
}

fn attribute(id: &str, value: Value) -> Condition {
    Condition::parse(&serde_json::json!({"type":"minecraft:environment_attribute_check",
        "attribute":id,"value":value}))
    .unwrap()
}

#[test]
fn environment_attributes_decode_their_own_value_and_provider_types() {
    use serde_json::json;
    use voxelcraft::loot_data::number::{Float, Int};
    use voxelcraft::loot_data::validate::{ParamSet, Validator};
    for (id, bad) in [
        ("gameplay/water_evaporates", json!("false")),
        ("gameplay/fast_lava", json!({"modifier":"or","argument":true})),
        ("gameplay/eyeblossom_open", json!("sometimes")),
        ("gameplay/bed_rule", json!({"can_sleep":"always"})),
        ("gameplay/villager_activity", json!("missing")),
        ("gameplay/sky_light_level", json!(15.1)),
        ("gameplay/creature_world_gen_spawn_probability", json!(1)),
        ("gameplay/natural_mob_spawns", json!({"spawns_by_category":{"bogus":[]},"spawn_costs":{}})),
        ("gameplay/natural_mob_spawns", json!({"spawns_by_category":{},"spawn_costs":{"pig":{"charge":1}}})),
        ("gameplay/surface_slime_spawn_chance", json!(-0.001)),
        ("visual/sky_color", json!("#ab")),
        ("visual/moon_phase", json!(0)),
        ("visual/fog_end_distance", json!(-1)),
        ("visual/cloud_height", json!(true)),
        ("audio/music_volume", json!(1.01)),
        ("demo:gameplay/fast_lava", json!(false)),
        ("minecraft:gameplay/missing", json!(false)),
    ] {
        let v = json!({"type":"environment_attribute_check","attribute":id,"value":bad});
        assert!(Condition::parse(&v).is_err(), "{v}");
    }
    assert!(Condition::parse(&json!({"type":"environment_attribute_check","attribute":"gameplay/fast_lava"})).is_err());
    let provider = |id| json!({"type":"environment_attribute","attribute":id});
    for id in ["gameplay/fast_lava", "visual/sky_color", "unknown", "x:visual/sun_angle"] {
        assert!(Float::parse(&provider(id)).is_err(), "{id}");
    }
    for id in ["gameplay/fast_lava", "gameplay/sky_light_level", "visual/sun_angle"] {
        assert!(Int::parse(&provider(id)).is_err(), "{id}");
    }
    for (name, value, positional) in [
        ("minecraft:gameplay/fast_lava", json!(true), false),
        ("gameplay/sky_light_level", json!(4.0), false),
        ("gameplay/water_evaporates", json!(true), true),
        ("visual/sun_angle", json!(0), true),
    ] {
        let table = Table::parse(&json!({"pools":[{"condition":{"type":"environment_attribute_check",
            "attribute":name,"value":value},"rolls":1,"entries":[{"type":"item","name":"diamond"}]}]}))
        .unwrap();
        let mut v = Validator::new(ParamSet::EMPTY, None);
        v.table("", &table);
        assert_eq!(!v.problems.is_empty(), positional, "{name}: {:?}", v.problems);
    }
}

#[test]
fn environment_checks_and_floats_share_an_unrounded_sample_without_random_draws() {
    use serde_json::json;
    use voxelcraft::loot_data::number::Float;
    let env = TestEnv { raining: true, time: Some(24_000 * 2 + 6000) };
    let mut rng = Script::default();
    let mut ctx = Ctx::new(&env, &mut rng);
    let sample = |name| Float::parse(&json!({"type":"minecraft:environment_attribute","attribute":name})).unwrap();
    // The non-positional sky level still receives weather without ORIGIN.
    let sky = sample("minecraft:gameplay/sky_light_level");
    assert_eq!(sky.get(&mut ctx), 11.5625);
    assert!(attribute("gameplay/sky_light_level", json!(11.5625)).test(&mut ctx));
    assert!(!attribute("gameplay/sky_light_level", json!(12)).test(&mut ctx));
    let melts = attribute("gameplay/snow_golem_melts", json!(true));
    let hive = attribute("gameplay/bees_stay_in_hive", json!(true));
    let phase = attribute("visual/moon_phase", json!("third_quarter"));
    let flowers = attribute("gameplay/eyeblossom_open", json!("default"));
    let slimes = sample("gameplay/surface_slime_spawn_chance");
    assert!(!melts.test(&mut ctx) && !hive.test(&mut ctx) && !phase.test(&mut ctx));
    assert!(flowers.test(&mut ctx));
    assert_eq!(slimes.get(&mut ctx), 0.0);
    assert!(attribute("visual/sky_color", json!([0.0, 0.0, 0.0])).test(&mut ctx));
    assert!(!attribute("visual/sky_color", json!([0.0, -0.0, 0.0])).test(&mut ctx));
    assert!(!attribute("visual/sky_color", json!([0.0, 2.0, 0.0])).test(&mut ctx));
    let bed = |message: Value| {
        attribute(
            "gameplay/bed_rule",
            json!({"can_set_spawn":"always", "can_sleep":"when_dark", "error_message":message}),
        )
    };
    assert!(bed(json!({"translate":"block.minecraft.bed.no_sleep"})).test(&mut ctx));
    assert!(!bed(json!("You can sleep only at night or during thunderstorms")).test(&mut ctx));
    assert!(!bed(json!({"translate":"block.minecraft.bed.no_sleep","bold":true})).test(&mut ctx));
    // Even identical spawn maps decode to distinct MobSpawnSettings objects.
    assert!(
        !attribute("gameplay/natural_mob_spawns", json!({"spawns_by_category":{},"spawn_costs":{}})).test(&mut ctx)
    );
    ctx.origin = Some(DVec3::ZERO);
    assert!(melts.test(&mut ctx) && hive.test(&mut ctx) && phase.test(&mut ctx));
    assert!(!flowers.test(&mut ctx));
    assert!(attribute("gameplay/eyeblossom_open", json!(false)).test(&mut ctx));
    assert!(attribute("gameplay/villager_activity", json!("minecraft:work")).test(&mut ctx));
    assert!(attribute("gameplay/monsters_burn", json!(true)).test(&mut ctx));
    assert!(!attribute("gameplay/can_pillager_patrol_spawn", json!(true)).test(&mut ctx));
    assert_eq!(slimes.get(&mut ctx), 0.25);
    assert_eq!(sample("visual/sun_angle").get(&mut ctx), 0.0);
    assert!(attribute("visual/moon_angle", json!(180)).test(&mut ctx));
    let night = TestEnv { raining: false, time: Some(24_000 * 5 + 21_062) };
    ctx.env = &night;
    assert!(attribute("gameplay/creaking_active", json!(true)).test(&mut ctx));
    assert!(attribute("gameplay/eyeblossom_open", json!(true)).test(&mut ctx));
    assert!(attribute("gameplay/can_pillager_patrol_spawn", json!(true)).test(&mut ctx));
    assert!(!attribute("gameplay/monsters_burn", json!(true)).test(&mut ctx));
    assert_eq!(sky.get(&mut ctx), 4.);
    assert_eq!(sample("gameplay/turtle_egg_hatch_chance").get(&mut ctx), 1.);
    assert!(rng.used_up());
}

#[test]
fn loot_enchantment_options_preserve_holder_order_and_compatibility() {
    use Enchantment::*;
    use serde_json::json;
    let apply = |v: Value, name: &str, draws: &[u32]| {
        let mut rng = Script::ints(draws);
        let mut ctx = Ctx::new(&NoEnv, &mut rng);
        let result = Function::parse(&v).unwrap().apply(Some(Stack::new(item(name), 1)), &mut ctx).unwrap();
        assert!(rng.used_up(), "{v}");
        result
    };
    let pick = |options| json!({"type":"enchant_randomly","options":options});
    // Omission walks all 43 registry entries in resource path order.
    assert_eq!(apply(json!({"type":"enchant_randomly"}), "book", &[42, 2]), enchanted("enchanted_book", WindBurst, 3));
    assert_eq!(apply(pick(json!("#missing")), "book", &[]), Stack::new(Item::BOOK, 1));
    assert_eq!(apply(pick(json!("#curse")), "book", &[0]), enchanted("enchanted_book", BindingCurse, 1));
    assert_eq!(apply(pick(json!("#minecraft:curse")), "book", &[1]), enchanted("enchanted_book", VanishingCurse, 1));
    assert_eq!(apply(pick(json!(["mending", "silk_touch"])), "book", &[1]), enchanted("enchanted_book", SilkTouch, 1));
    assert_eq!(apply(pick(json!("minecraft:mending")), "book", &[0]), enchanted("enchanted_book", Mending, 1));
    for options in [json!([]), json!("#smelts_loot"), json!("#missing")] {
        assert_eq!(apply(pick(options), "stick", &[]), Stack::new(Item::STICK, 1));
    }
    assert_eq!(
        apply(json!({"type":"enchant_randomly","only_compatible":false,"options":"#smelts_loot"}), "stick", &[0, 1]),
        enchanted("stick", FireAspect, 2)
    );
    assert!(Function::parse(&pick(json!(["#curse"]))).is_err());
    for bad in [json!(false), json!(null), json!([1])] {
        assert!(Function::parse(&pick(bad)).is_err());
    }
}

#[test]
fn composite_conditions() {
    assert!(plain("inverted"), "no player killed it");
    assert!(plain("any_of"), "no explosion: it survives");
    assert!(!plain("all_of"));
    assert!(plain("all_of_one"), "a single term in place of a list");
    let player = ada();
    assert!(!holds("inverted", &mut Script::default(), |c| c.attacking_player = Some(&player)));
}

#[test]
fn random_chance_draws_one_float() {
    for (draw, want) in [(0.2, true), (0.25, false), (0.3, false)] {
        let mut rng = Script::floats(&[draw]);
        assert_eq!(holds("random_chance", &mut rng, |_| {}), want, "{draw}");
        assert!(rng.used_up());
    }
    // A score provider: Ada's luck 5, scaled by 0.1.
    let this = ada();
    assert!(holds("random_chance_score", &mut Script::floats(&[0.49]), |c| c.this = Some(&this)));
    assert!(!holds("random_chance_score", &mut Script::floats(&[0.51]), |c| c.this = Some(&this)));
}

#[test]
fn random_chance_with_enchanted_bonus_reads_the_attacker() {
    let mut killer = ada();
    killer.equipment[0] = Some(enchanted("diamond_sword", Enchantment::Looting, 3));
    // Looting III: 0.06 + 0.01 * 2.
    assert!(holds("random_chance_with_enchanted_bonus", &mut Script::floats(&[0.079]), |c| c.attacker = Some(&killer)));
    assert!(!holds("random_chance_with_enchanted_bonus", &mut Script::floats(&[0.081]), |c| c.attacker = Some(&killer)));
    assert!(holds("random_chance_with_enchanted_bonus", &mut Script::floats(&[0.049]), |_| {}));
    assert!(!holds("random_chance_with_enchanted_bonus", &mut Script::floats(&[0.051]), |_| {}));
}

#[test]
fn entity_conditions() {
    let mut sneaker = ada();
    sneaker.flags.sneaking = true;
    let walker = ada();
    assert!(holds("sneaking", &mut Script::default(), |c| c.this = Some(&sneaker)));
    assert!(!holds("sneaking", &mut Script::default(), |c| c.this = Some(&walker)));
    assert!(!plain("sneaking"), "no entity, no match");
    assert!(holds("any_entity", &mut Script::default(), |c| c.this = Some(&walker)));
    assert!(!holds("zombie", &mut Script::default(), |c| c.this = Some(&walker)));
    assert!(holds("killed_by_player", &mut Script::default(), |c| c.attacking_player = Some(&walker)));
    assert!(!plain("killed_by_player"));
    assert!(holds("entity_scores", &mut Script::default(), |c| c.this = Some(&walker)));
    let mut stranger = ada();
    stranger.holder = Some("Bo".into());
    assert!(!holds("entity_scores", &mut Script::default(), |c| c.this = Some(&stranger)));
    // `reference`: the pack's `sneaking` predicate by id.
    assert!(holds("reference", &mut Script::default(), |c| c.this = Some(&sneaker)));
    assert!(!holds("reference", &mut Script::default(), |c| c.this = Some(&walker)));
    // A predicate that refers back to itself stops: the inner visit fails.
    assert!(plain("loop"));
}

#[test]
fn block_tool_and_explosion_conditions() {
    let ripe = BlockView { id: "minecraft:wheat".into(), properties: vec![("age".into(), "7".into())] };
    let young = BlockView { id: "minecraft:wheat".into(), properties: vec![("age".into(), "3".into())] };
    assert!(holds("match_block", &mut Script::default(), |c| c.block_state = Some(ripe)));
    assert!(!holds("match_block", &mut Script::default(), |c| c.block_state = Some(young)));
    let silk = enchanted("diamond_pickaxe", Enchantment::SilkTouch, 1);
    assert!(holds("match_tool", &mut Script::default(), |c| c.tool = Some(Some(silk))));
    let bare = Stack::new(item("diamond_pickaxe"), 1);
    assert!(!holds("match_tool", &mut Script::default(), |c| c.tool = Some(Some(bare))));
    // Fortune II: the third chance.
    let fortune = enchanted("diamond_pickaxe", Enchantment::Fortune, 2);
    assert!(holds("table_bonus", &mut Script::floats(&[0.08]), |c| c.tool = Some(Some(fortune))));
    assert!(!holds("table_bonus", &mut Script::floats(&[0.09]), |c| c.tool = Some(Some(fortune))));
    // Fortune past the list keeps its last chance.
    let lots = enchanted("diamond_pickaxe", Enchantment::Fortune, 9);
    assert!(holds("table_bonus", &mut Script::floats(&[0.099]), |c| c.tool = Some(Some(lots))));
    // A radius-4 explosion: kept at a draw of at most 1/4.
    assert!(holds("survives_explosion", &mut Script::floats(&[0.25]), |c| c.explosion_radius = Some(4.0)));
    assert!(!holds("survives_explosion", &mut Script::floats(&[0.26]), |c| c.explosion_radius = Some(4.0)));
}

#[test]
fn damage_location_weather_time_and_value_conditions() {
    let frog = EntityView { kind: "minecraft:frog".into(), ..Default::default() };
    let zombie = EntityView { kind: "minecraft:zombie".into(), ..Default::default() };
    let by = |e: &EntityView| DamageView {
        kind: "minecraft:mob_attack".into(),
        source: Some(Box::new(e.clone())),
        ..Default::default()
    };
    assert!(holds("damage_source_properties", &mut Script::default(), |c| c.damage = Some(by(&frog))));
    assert!(!holds("damage_source_properties", &mut Script::default(), |c| c.damage = Some(by(&zombie))));
    // The origin is at y 65; the offset reads the sand below.
    assert!(plain("location_check"));
    assert!(!holds("location_check", &mut Script::default(), |c| c.origin = Some(DVec3::new(0.5, 70.0, 0.5))));
    assert!(plain("weather_check"));
    // Day 3 at 13000: the period wraps it into the night range.
    assert!(plain("time_check"));
    assert!(plain("int_value_check"), "2 + Ada's 3 kills");
    assert!(plain("float_value_check"));
    assert!(holds("enchantment_active_check", &mut Script::default(), |c| c.enchantment_active = Some(true)));
    assert!(!holds("enchantment_active_check", &mut Script::default(), |c| c.enchantment_active = Some(false)));
}

/// `name` applied to `stack` with `rng`'s draws.
fn applied<'a>(name: &str, stack: Stack, rng: &'a mut Script, setup: impl FnOnce(&mut Ctx<'a>)) -> Option<Stack> {
    let f = function(name);
    let mut ctx = Ctx::new(&NoEnv, rng);
    ctx.registries = Some(registries());
    setup(&mut ctx);
    f.apply(Some(stack), &mut ctx)
}

fn count<'a>(name: &str, stack: Stack, rng: &'a mut Script, setup: impl FnOnce(&mut Ctx<'a>)) -> u8 {
    applied(name, stack, rng, setup).map_or(0, |s| s.count)
}

#[test]
fn counts_and_limits() {
    let stick = |n| Stack::new(Item::STICK, n);
    // `uniform` 1..3: `nextInt(3) + 1`.
    assert_eq!(count("set_count", stick(1), &mut Script::ints(&[2]), |_| {}), 3);
    assert_eq!(count("set_count_add", stick(5), &mut Script::default(), |_| {}), 3);
    assert_eq!(applied("set_count_add", stick(1), &mut Script::default(), |_| {}), None, "below one is empty");
    assert_eq!(count("limit_count", stick(10), &mut Script::default(), |_| {}), 4);
    assert_eq!(count("sequence", stick(1), &mut Script::default(), |_| {}), 7, "a list is a sequence");
    assert_eq!(count("reference", stick(1), &mut Script::default(), |_| {}), 2, "the pack's `double`");
    assert_eq!(count("conditional", stick(1), &mut Script::default(), |_| {}), 1, "its condition fails");
    let player = ada();
    assert_eq!(count("conditional", stick(1), &mut Script::default(), |c| c.attacking_player = Some(&player)), 9);
}

#[test]
fn bonus_formulas_follow_java() {
    let ore = Stack::new(item("diamond"), 1);
    let tool = |level| Some(Some(enchanted("diamond_pickaxe", Enchantment::Fortune, level)));
    // ore_drops at Fortune III: `count * (max(nextInt(5) - 1, 0) + 1)`.
    assert_eq!(count("ore_drops", ore, &mut Script::ints(&[4]), |c| c.tool = tool(3)), 4);
    assert_eq!(count("ore_drops", ore, &mut Script::ints(&[0]), |c| c.tool = tool(3)), 1);
    assert_eq!(count("ore_drops", ore, &mut Script::default(), |_| {}), 1, "no tool, no draw");
    // binomial at Fortune I: four draws below 0.5714286.
    assert_eq!(count("binomial", ore, &mut Script::floats(&[0.1, 0.9, 0.5, 0.6]), |c| c.tool = tool(1)), 3);
    // uniform at Fortune II, multiplier 2: `count + nextInt(5)`.
    assert_eq!(count("uniform_bonus", ore, &mut Script::ints(&[3]), |c| c.tool = tool(2)), 4);
    // explosion_decay at radius 2: each item kept at a draw of at most 0.5.
    let four = Stack::new(item("diamond"), 4);
    let mut rng = Script::floats(&[0.4, 0.6, 0.5, 0.9]);
    assert_eq!(count("explosion_decay", four, &mut rng, |c| c.explosion_radius = Some(2.0)), 2);
    assert_eq!(count("explosion_decay", four, &mut Script::default(), |_| {}), 4, "no explosion");
    // enchanted_count_increase: Looting II times a draw of 0.5, rounded.
    let mut killer = ada();
    killer.equipment[0] = Some(enchanted("diamond_sword", Enchantment::Looting, 2));
    let one = Stack::new(Item::STICK, 1);
    assert_eq!(count("enchanted_count_increase", one, &mut Script::floats(&[0.5]), |c| c.attacker = Some(&killer)), 2);
    assert_eq!(count("enchanted_count_increase", one, &mut Script::default(), |_| {}), 1, "no attacker");
}

#[test]
fn item_changing_functions() {
    let sword = Stack::new(item("diamond_sword"), 1);
    let max = f32::from(sword.item.durability().unwrap());
    // `add`: 1 - clamp(-0.25 + 1, 0, 1) of the durability is damage.
    let worn = applied("set_damage_add", sword, &mut Script::default(), |_| {}).unwrap();
    assert_eq!(worn.damage, (0.25 * max).floor() as u16);
    let half = applied("set_damage", sword, &mut Script::default(), |_| {}).unwrap();
    assert_eq!(half.damage, (0.5 * max).floor() as u16);
    let iron = applied("furnace_smelt", Stack::new(item("raw_iron"), 3), &mut Script::default(), |_| {}).unwrap();
    assert_eq!((iron.item, iron.count), (item("iron_ingot"), 3));
    let book = applied("set_enchantments", Stack::new(Item::BOOK, 1), &mut Script::default(), |_| {}).unwrap();
    assert_eq!(book.item, Item::ENCHANTED_BOOK);
    assert_eq!(book.enchants.level(Enchantment::Sharpness), 3);
    let named = applied("set_name", sword, &mut Script::default(), |_| {}).unwrap();
    assert_eq!(named.name.as_str(), Some("Lucky"));
    let mut zed = ada();
    zed.custom_name = Some("Zed".into());
    let copied = applied("copy_name", sword, &mut Script::default(), |c| c.this = Some(&zed)).unwrap();
    assert_eq!(copied.name.as_str(), Some("Zed"));
    let potion = Stack::new(item("potion"), 1);
    assert_ne!(applied("set_potion", potion, &mut Script::default(), |_| {}).unwrap().item, potion.item);
    assert_eq!(applied("discard", sword, &mut Script::default(), |_| {}), None);
    assert_eq!(count("filtered", Stack::new(Item::STICK, 1), &mut Script::default(), |_| {}), 5);
    assert_eq!(applied("filtered", sword, &mut Script::default(), |_| {}), None, "on_fail discards");
    let labeled = applied("set_lore", sword, &mut Script::default(), |_| {}).unwrap();
    assert_eq!(voxelcraft::inventory::extra::lore_lines(&labeled)[0].as_str(), "Old");
    assert_eq!(Stack { extra: None, ..labeled }, sword);
    assert_eq!(applied("unsupported", sword, &mut Script::default(), |_| {}), Some(sword));
}

/// A table's own random sequence at a seed.
fn sequence(id: &str, seed: u64) -> Xoroshiro {
    Xoroshiro::sequence(seed, id)
}

fn roll<'a>(id: &str, rng: &'a mut Xoroshiro, setup: impl FnOnce(&mut Ctx<'a>)) -> Vec<Stack> {
    let table = registries().loot_tables[id].clone();
    let mut ctx = Ctx::new(&NoEnv, rng);
    ctx.registries = Some(registries());
    setup(&mut ctx);
    table.roll(&mut ctx)
}

#[test]
fn an_excessive_second_pool_delivers_no_partial_loot_or_random_draws() {
    use serde_json::json;
    let prize = json!({"type":"item","name":"diamond"});
    for rolls in [json!(i32::MAX), json!({"type":"binomial","n":i32::MAX,"p":0.5})] {
        let table = Table::parse(&json!({"pools":[
            {"rolls":1,"entries":[prize]},
            {"rolls":rolls,"entries":[prize]}
        ]}))
        .unwrap();
        let mut random = Script::default();
        assert!(table.roll(&mut Ctx::new(&NoEnv, &mut random)).is_empty());
    }
}

#[test]
fn a_pool_with_a_weight_sum_above_the_signed_limit_does_not_draw() {
    let table = Table::parse(&serde_json::json!({"pools":[
        {"rolls":1,"entries":[
            {"type":"item","name":"diamond","weight":i32::MAX},
            {"type":"item","name":"gold_ingot","weight":1}
        ]},
        {"rolls":1,"entries":[{"type":"item","name":"stick"}]}
    ]}))
    .unwrap();
    let mut random = Script::default();
    assert_eq!(table.roll(&mut Ctx::new(&NoEnv, &mut random)), [Stack::new(Item::STICK, 1)]);
}

#[test]
fn the_reward_limit_counts_all_pools_and_discards_the_whole_oversized_result() {
    use serde_json::json;
    let prize = json!({"type":"item","name":"diamond"});
    for (extra, expected) in [(1, 65_536), (2, 0)] {
        let table = Table::parse(&json!({"pools":[
            {"rolls":65_535,"entries":[prize]},
            {"rolls":extra,"entries":[prize]}
        ]}))
        .unwrap();
        let mut random = Script::default();
        assert_eq!(table.roll(&mut Ctx::new(&NoEnv, &mut random)).len(), expected);
    }
}

#[test]
fn tables_roll_their_pools() {
    let counts = |s: &[Stack]| s.iter().map(|s| (s.item, s.count)).collect::<Vec<_>>();
    let stone = item("stone");
    assert_eq!(
        counts(&roll("voxelcraft_test:stones", &mut sequence("voxelcraft_test:stones", 1), |_| {})),
        [(stone, 64), (stone, 36)],
        "split to stack size"
    );
    assert_eq!(
        counts(&roll("voxelcraft_test:nested", &mut sequence("voxelcraft_test:nested", 1), |_| {})),
        [(stone, 10)],
        "the entry's limit applies inside"
    );
    let wool = roll("voxelcraft_test:tag", &mut sequence("voxelcraft_test:tag", 1), |_| {});
    assert_eq!(wool.len(), 16, "an unexpanded tag gives every item");
    assert!(roll("voxelcraft_test:killed", &mut sequence("voxelcraft_test:killed", 1), |_| {}).is_empty());
    let player = ada();
    assert_eq!(
        counts(&roll("voxelcraft_test:killed", &mut sequence("voxelcraft_test:killed", 1), |c| c.attacking_player =
            Some(&player))),
        [(item("emerald"), 1)]
    );
    for seed in 0..20 {
        let a = roll("voxelcraft_test:weighted", &mut sequence("voxelcraft_test:weighted", seed), |_| {});
        assert_eq!(
            a,
            roll("voxelcraft_test:weighted", &mut sequence("voxelcraft_test:weighted", seed), |_| {}),
            "the same seed, the same roll"
        );
        assert!(a.len() <= 4 && a.iter().all(|s| s.item == item("diamond") || s.item == item("dirt")));
    }
    // Luck raises the diamond's weight by its quality.
    let diamonds = |luck: f32| -> usize {
        (0..200)
            .map(|seed| {
                roll("voxelcraft_test:weighted", &mut sequence("voxelcraft_test:weighted", seed), |c| c.luck = luck)
            })
            .map(|r| r.iter().filter(|s| s.item == item("diamond")).count())
            .sum()
    };
    assert!(diamonds(3.0) > diamonds(0.0) * 3);
}

#[test]
fn bad_pack_files_are_reported() {
    let bad = vec![("minecraft:bad".to_string(), br#"{"type":"minecraft:nope"}"#.to_vec())];
    let r = Registries::from_sources(&bad, &[], &[], &[]);
    assert_eq!(r.errors, ["Couldn't parse element predicate/minecraft:bad: Unknown loot condition type: nope"]);
    assert!(Table::parse(&serde_json::json!({"pools": [{"rolls": 1}]})).is_err());
}

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo" in an empty sky, with the fixture's pack.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    storage: CommandStorage,
    outputs: Vec<Output>,
}

impl Game {
    fn new() -> Self {
        Self::in_dimension(Dimension::Overworld)
    }

    fn in_dimension(dimension: Dimension) -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::for_dimension(1, dimension)), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
        };
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        let guest = PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0);
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![("Ada", host), ("Bo", guest)],
            storage: CommandStorage::default(),
            outputs: Vec::new(),
        }
    }

    fn run_as(&mut self, level: PermissionLevel, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let dimension = self.world.generator.dimension;
        let levels = vec![LevelRef { dimension, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, dimension, levels, &self.rules, 7);
        server.storage = Some(&mut self.storage);
        server.loot.registries = Some(registries());
        let reply = server.run(0, level, line);
        self.outputs.extend(std::mem::take(&mut server.outputs));
        reply
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run_as(PermissionLevel::Owners, line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run_as(PermissionLevel::Owners, line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    fn ada(&self) -> &voxelcraft::inventory::Inventory {
        &self.players[0].1.inventory
    }

    fn chest(&self) -> [Option<Stack>; 27] {
        self.world.chest(IVec3::new(10, 150, 10)).unwrap().slots
    }
}

#[test]
fn selector_predicate_option() {
    let mut g = Game::new();
    g.ok("summon zombie ~2 ~ ~");
    g.ok("summon cow ~3 ~ ~");
    assert_eq!(g.ok("tag @e[predicate=voxelcraft_test:zombie] add z"), "Added tag 'z' to Zombie");
    assert_eq!(g.ok("tag @e[type=!player,predicate=!voxelcraft_test:zombie] add c"), "Added tag 'c' to Cow");
    // Repeatable, and an unknown predicate matches nothing either way.
    assert_eq!(
        g.err("tag @e[predicate=voxelcraft_test:zombie,predicate=!voxelcraft_test:zombie] add x"),
        "No entity was found"
    );
    assert_eq!(g.err("tag @e[predicate=voxelcraft_test:nope] add x"), "No entity was found");
    assert_eq!(g.err("tag @e[predicate=!voxelcraft_test:nope] add x"), "No entity was found");
    // An NBT predicate on the tags just added.
    g.ok("tag @e[type=cow] add chosen");
    assert_eq!(g.ok("kill @e[predicate=voxelcraft_test:tagged]"), "Killed Cow");
    // Sneaking players.
    g.players[1].1.player.sneaking = true;
    assert_eq!(g.ok("tag @a[predicate=voxelcraft_test:sneaking] add s"), "Added tag 's' to Bo");
}

#[test]
fn execute_if_predicate() {
    let mut g = Game::new();
    assert_eq!(g.err("execute if predicate voxelcraft_test:sneaking"), "Test failed");
    g.players[0].1.player.sneaking = true;
    assert_eq!(g.ok("execute if predicate voxelcraft_test:sneaking"), "Test passed");
    assert_eq!(g.err("execute unless predicate voxelcraft_test:sneaking"), "Test failed");
    assert_eq!(g.ok("execute if predicate {type:\"minecraft:weather_check\",raining:false}"), "Test passed");
    assert_eq!(
        g.err("execute if predicate voxelcraft_test:nope"),
        "Can't find element 'voxelcraft_test:nope' in registry 'minecraft:predicate'"
    );
    assert!(g.err("execute if predicate {type:\"minecraft:nope\"}").starts_with("Failed to parse structure"));
    // `as @e`: each entity is `this`.
    g.ok("summon zombie ~2 ~ ~");
    assert_eq!(g.ok("execute as @e[type=zombie] if predicate voxelcraft_test:zombie"), "Test passed");
}

/// Keep the pack's JSON and the command's SNBT on their real decoding paths.
fn environment_dimension(attributes: Value) -> Result<Dimension, String> {
    use serde_json::json;
    use voxelcraft::datapack::{DataPacks, LoadedPack};
    use voxelcraft::world::custom_dimension::Registry;
    let stem = json!({
        "type":{"min_y":-64,"height":384,"logical_height":128,"coordinate_scale":1,
            "has_ceiling":false,"has_skylight":true,"has_ender_dragon_fight":false,
            "ambient_light":0.0,"infiniburn":"#minecraft:infiniburn_overworld",
            "monster_spawn_block_light_limit":0,"monster_spawn_light_level":7,"attributes":attributes},
        "generator":{"type":"noise","settings":"overworld","biome_source":{"type":"fixed","biome":"plains"}}
    });
    let pack =
        LoadedPack::from_files("file/test", [("test/dimension/room.json".into(), stem.to_string().into_bytes())]);
    Ok(Registry::from_packs(&DataPacks::from_packs(vec![pack]))?.custom()[0])
}

fn inline_attribute(name: &str, value: &str) -> String {
    format!("{{type:'minecraft:environment_attribute_check',attribute:'{name}',value:{value}}}")
}

#[test]
fn inline_environment_bed_flags_follow_nbt_boolean_fields() {
    use serde_json::json;
    let bed = json!({"can_sleep":"never","can_set_spawn":"never","destroy_on_use":true,"destroy_on_leave":false});
    let straw = json!({"can_sleep":"always","can_set_spawn":"never","destroy_on_use":false,"destroy_on_leave":true});
    let level = environment_dimension(json!({"gameplay/bed_rule":bed, "gameplay/straw_bed_rule":straw})).unwrap();
    let mut g = Game::in_dimension(level);
    let check = |flag| {
        inline_attribute(
            "minecraft:gameplay/bed_rule",
            &format!("{{can_sleep:never,can_set_spawn:never,destroy_on_use:{flag},destroy_on_leave:false}}"),
        )
    };
    for flag in ["true", "1b", "-2b", "0.25d"] {
        assert_eq!(g.ok(&format!("execute if predicate {}", check(flag))), "Test passed");
    }
    for flag in ["false", "0b", "-0.0f"] {
        assert_eq!(g.err(&format!("execute if predicate {}", check(flag))), "Test failed");
    }
    assert!(g.err(&format!("execute if predicate {}", check("'true'"))).starts_with("Failed to parse structure"));
    let straw = inline_attribute("gameplay/straw_bed_rule", &straw.to_string());
    let both = format!("{{type:all_of,terms:[{straw},{{type:inverted,term:{}}}]}}", check("0b"));
    assert_eq!(g.ok(&format!("execute if predicate {both}")), "Test passed");
}

#[test]
fn inline_environment_bed_components_compare_styles_and_keep_numeric_payloads() {
    use serde_json::json;
    // 65536 decodes as an int in both versions of the custom click payload.
    // The "with" on the literal is not a component list.
    let mut bed = json!({"can_sleep":"when_dark","can_set_spawn":"always","error_message":{
        "translate":"test.rest","bold":true,"shadow_color":1,"with":[{"text":"now","italic":false,"with":[{"bold":1}]}],
        "extra":[{"text":"!","underlined":true,"obfuscated":false}],
        "hover_event":{"action":"show_text","value":{"text":"later","strikethrough":true}},
        "click_event":{"action":"custom","id":"test:rest","payload":{"bold":65536}}
    }});
    let mut g = Game::in_dimension(environment_dimension(json!({"gameplay/bed_rule":bed})).unwrap());
    let command = |v: &Value| format!("execute if predicate {}", inline_attribute("gameplay/bed_rule", &v.to_string()));
    assert_eq!(g.ok(&command(&bed)), "Test passed");
    // An explicit false style differs from inheritance.
    bed["error_message"]["with"][0].as_object_mut().unwrap().remove("italic");
    assert_eq!(g.err(&command(&bed)), "Test failed");
    bed["error_message"]["with"][0]["italic"] = json!(false);
    bed["error_message"]["bold"] = json!(0.25);
    assert_eq!(g.ok(&command(&bed)), "Test passed");
    bed["error_message"]["bold"] = json!(false);
    assert_eq!(g.err(&command(&bed)), "Test failed");
    bed["error_message"]["bold"] = json!("true");
    assert!(g.err(&command(&bed)).starts_with("Failed to parse structure"));
}

#[test]
fn inline_environment_music_decodes_each_track_and_preserves_delays() {
    use serde_json::json;
    let track =
        |replace| json!({"sound":"minecraft:music.game","min_delay":0,"max_delay":1,"replace_current_music":replace});
    let mut music = json!({"default":track(true),"creative":track(false),"underwater":track(true)});
    let mut g = Game::in_dimension(environment_dimension(json!({"audio/background_music":music})).unwrap());
    let command =
        |v: &Value| format!("execute if predicate {}", inline_attribute("audio/background_music", &v.to_string()));
    assert_eq!(g.ok(&command(&music)), "Test passed");
    for (key, expected) in [("default", true), ("creative", false), ("underwater", true)] {
        music[key]["replace_current_music"] = json!(!expected);
        assert_eq!(g.err(&command(&music)), "Test failed");
        music[key]["replace_current_music"] = json!(expected);
    }
    music["creative"].as_object_mut().unwrap().remove("replace_current_music");
    assert_eq!(g.ok(&command(&music)), "Test passed");
    music["creative"]["replace_current_music"] = json!("false");
    assert!(g.err(&command(&music)).starts_with("Failed to parse structure"));
}

#[test]
fn inline_environment_conditions_keep_their_format_inside_providers_modifiers_and_tables() {
    let mut g = Game::new();
    let cool = inline_attribute("gameplay/fast_lava", "false");
    let straw = inline_attribute(
        "gameplay/straw_bed_rule",
        "{can_sleep:when_dark,can_set_spawn:never,destroy_on_leave:1b,error_message:{translate:'block.minecraft.bed.no_sleep'}}",
    );
    let count = format!("{{type:conditional,condition:{straw},on_true:3}}");
    let check = format!("{{type:int_value_check,value:{count},test:3}}");
    assert_eq!(g.ok(&format!("execute if predicate {check}")), "Test passed");
    assert_eq!(g.ok(&format!("compute default float {count}")), "Number provider returned value 3");
    let cases = format!("{{type:number_dispatcher,cases:[{{condition:{cool},value:{count}}}]}}");
    assert_eq!(g.ok(&format!("compute default integer {cases}")), "Number provider returned value 3");
    let pool = format!("{{condition:{cool},rolls:1,entries:[{{type:item,name:stone,condition:{straw}}}]}}");
    g.ok(&format!("loot give @s loot {{pools:[{pool}]}}"));
    assert_eq!(g.ada().slots[0], Some(Stack::new(item("stone"), 1)));
    g.ok(&format!("item modify entity @s hotbar.0 {{type:set_count,condition:{cool},count:{count}}}"));
    assert_eq!(g.ada().slots[0], Some(Stack::new(item("stone"), 3)));
}

#[test]
fn environment_attribute_json_requires_booleans_in_predicates_and_dimensions() {
    use serde_json::json;
    for (name, value) in [
        ("gameplay/bed_rule", json!({"can_sleep":"never","can_set_spawn":"never","destroy_on_use":1})),
        ("gameplay/straw_bed_rule", json!({"can_sleep":"never","can_set_spawn":"never","destroy_on_leave":0})),
        (
            "audio/background_music",
            json!({"default":{"sound":"music.game","min_delay":0,"max_delay":1,"replace_current_music":1}}),
        ),
        (
            "gameplay/bed_rule",
            json!({"can_sleep":"never","can_set_spawn":"never","error_message":{"text":"no","bold":1}}),
        ),
        ("gameplay/fast_lava", json!(1)),
    ] {
        let predicate = json!({"type":"environment_attribute_check","attribute":name,"value":value});
        assert!(Condition::parse(&predicate).is_err(), "{predicate}");
        let count = json!({"type":"conditional","condition":predicate,"on_true":1});
        assert!(Function::parse(&json!({"type":"set_count","count":count})).is_err(), "{predicate}");
        let pool = json!({"condition":predicate,"rolls":1,"entries":[{"type":"item","name":"stone"}]});
        assert!(Table::parse(&json!({"pools":[pool]})).is_err(), "{predicate}");
        assert!(environment_dimension(json!({name:value})).is_err(), "{predicate}");
    }
}

#[test]
fn movement_tests_read_blocks_per_second_once() {
    let mut g = Game::new();
    g.players[0].1.player.vel = DVec3::new(3.0, -12.0, 4.0);
    let check = |motion| {
        format!(r#"execute if predicate {{type:entity_properties,entity:this,predicate:{{movement:{{{motion}}}}}}}"#)
    };
    assert_eq!(g.ok(&check("x:3,y:-12,z:4,horizontal_speed:5,vertical_speed:12,speed:13")), "Test passed");
    assert_eq!(g.err(&check("speed:{min:14}")), "Test failed");
}

#[test]
fn fluid_predicates_distinguish_sources_flow_empty_and_unloaded_cells() {
    use voxelcraft::datapack::game_loot::WorldEnv;
    let mut g = Game::new();
    let check = |state: &str| format!("execute if predicate {{type:location_check,predicate:{{fluid:{{{state}}}}}}}");
    let dry = check("fluids:empty");
    assert_eq!(g.ok(&dry), "Test passed");
    assert_eq!(g.err(&format!("execute positioned 8000 150 8000 run {dry}")), "Test failed");

    let at = FEET.floor().as_ivec3();
    for (block, id, source, level) in [
        (Block::WATER, "water", true, 8),
        (Block::flowing_water(3), "water", false, 5),
        (Block::FALLING_WATER, "water", false, 8),
        (Block::STONE_SLAB.with_water(true), "water", true, 8),
        (Block::LAVA, "lava", true, 8),
        (Block::flowing_lava(7), "lava", false, 1),
        (Block::FALLING_LAVA, "lava", false, 8),
    ] {
        assert!(g.world.set_block(at, block));
        let view = WorldEnv(&g.world).fluid(at).unwrap();
        assert_eq!(view.id, format!("minecraft:{id}"));
        assert_eq!(view.property("source"), Some(source.to_string().as_str()));
        assert_eq!(view.property("level"), Some(level.to_string().as_str()));
        let state = format!("fluids:{id},state:{{source:\"{source}\",level:\"{level}\"}}");
        assert_eq!(g.ok(&check(&state)), "Test passed");
        assert_eq!(g.err(&dry), "Test failed");
    }
}

#[test]
fn item_replace_fill_override_and_modify() {
    let mut g = Game::new();
    assert_eq!(g.ok("item replace entity @s hotbar.0 with stick 5"), "Replaced 1 slot(s) on Ada with [Stick]");
    assert_eq!(g.ada().slots[0], Some(Stack::new(Item::STICK, 5)));
    // Only the head and hands take anything.
    assert_eq!(
        g.err("item replace entity @s armor.chest with stick"),
        "No targets accepted item [Stick] into the specified slots"
    );
    g.ok("item replace entity @s armor.head with stick");
    assert_eq!(g.ada().armor[0], Some(Stack::new(Item::STICK, 1)));
    g.ok("item replace entity @s armor.chest with diamond_chestplate");
    assert_eq!(g.ada().armor[1].map(|s| s.item), Some(item("diamond_chestplate")));
    // `fill` cycles, `override` empties what follows.
    assert_eq!(g.ok("item fill entity @s hotbar.* with diamond 2"), "Replaced 9 slot(s) on Ada with [Diamond]");
    assert!(g.ada().slots[..9].iter().all(|s| *s == Some(Stack::new(item("diamond"), 2))));
    g.ok("item replace entity @s hotbar.0 with apple");
    assert_eq!(g.ok("item override entity @s hotbar.* from entity @s hotbar.0"), "Replaced 9 slot(s) on Ada");
    assert_eq!(g.ada().slots[0], Some(Stack::new(item("apple"), 1)));
    assert!(g.ada().slots[1..9].iter().all(Option::is_none));
    // Into a chest, through a modifier.
    g.ok("setblock 10 150 10 chest");
    assert_eq!(
        g.ok("item replace block 10 150 10 container.0 from entity @s hotbar.0 voxelcraft_test:double"),
        "Replaced 1 slot(s) at 10, 150, 10"
    );
    assert_eq!(g.chest()[0], Some(Stack::new(item("apple"), 2)));
    // Java 26.4's `modify` passes every slot, empty ones too, through the
    // modifier; an empty slot stays empty but counts.
    g.ok("item replace entity @s hotbar.3 with iron_sword");
    assert_eq!(g.ok("item modify entity @s hotbar.* voxelcraft_test:sharpen"), "Modified 9 slot(s) on Ada");
    let sword = g.ada().slots[3].unwrap();
    assert_eq!((sword.enchants.level(Enchantment::Sharpness), sword.name.as_str()), (2, Some("Edge")));
    assert!(g.ada().slots[1].is_none());
    // A pack's slot sources: the stick slots only, and the chest's first two.
    g.ok("item replace entity @s hotbar.5 with stick");
    assert_eq!(
        g.ok("item replace entity @s voxelcraft_test:sticks with gold_ingot"),
        "Replaced 1 slot(s) on Ada with [Gold Ingot]"
    );
    assert_eq!(g.ada().slots[5].map(|s| s.item), Some(item("gold_ingot")));
    assert_eq!(
        g.ok("item fill block 10 150 10 voxelcraft_test:first_two with coal"),
        "Replaced 2 slot(s) at 10, 150, 10 with [Coal]"
    );
    assert!(g.chest()[2].is_none());
    // Two players.
    assert_eq!(
        g.ok("item replace entity @a weapon.offhand with shield"),
        "Replaced slot(s) on 2 entities with [Shield]"
    );
    assert_eq!(g.players[1].1.inventory.offhand.map(|s| s.item), Some(Item::SHIELD));
    // A mob's equipment.
    g.ok("summon zombie ~2 ~ ~");
    assert_eq!(
        g.ok("item replace entity @e[type=zombie] weapon.mainhand with iron_axe"),
        "Replaced 1 slot(s) on Zombie with [Iron Axe]"
    );
}

#[test]
fn slot_source_commands_check_ownership_and_copy_the_live_executors_stacks() {
    let mut g = Game::new();
    let bad = r#"{type:"slot_range",source:"block_entity",slots:"container.0"}"#;
    for line in [
        format!("item replace entity @s {bad} with emerald"),
        format!("item modify entity @s {bad} voxelcraft_test:double"),
        format!("item replace entity @s hotbar.1 from entity @s {bad}"),
    ] {
        assert_eq!(g.err(&line), "Argument validation failed, see log file for details");
    }
    assert!(g.ada().slots.iter().all(Option::is_none));
    g.ok("item replace entity @s hotbar.1 with apple 4");
    g.ok(r#"loot replace entity @s hotbar.2 loot {pools:[{rolls:1,entries:[{type:"slots",slot_source:{type:"slot_range",source:"this",slots:"hotbar.1"}}]}]}"#);
    assert_eq!(g.ada().slots[1..=2], [Some(Stack::new(item("apple"), 4)); 2]);
}

#[test]
fn nested_slot_sources_edit_the_owner_and_copy_contents_into_loot_without_draining_it() {
    use voxelcraft::inventory::{stack_from_str, stack_to_string};
    let mut g = Game::new();
    let box_slots =
        r#"{type:"contents",component:"minecraft:container",slot_source:{type:"slot_range",slots:"hotbar.0"}}"#;
    let contents = format!(r#"{{type:"contents",component:"bundle_contents",slot_source:{box_slots}}}"#);
    g.ok("item replace entity @s hotbar.0 with shulker_box");
    g.ok(&format!("item replace entity @s {box_slots} with bundle"));
    g.ok(&format!("item replace entity @s {contents} with apple 3"));
    g.ok(&format!(r#"item modify entity @s {contents} {{type:"set_count",count:3,add:true}}"#));
    let before = g.ada().slots[0].unwrap();
    let bundle = voxelcraft::content::shulker_box::contents(&before)[0].unwrap();
    assert_eq!(bundle.bundle_contents(), [Stack::new(item("apple"), 6)]);
    assert_eq!(stack_from_str(&stack_to_string(Some(before))), Some(Some(before)));
    g.ok(&format!("item replace entity @s hotbar.1 from entity @s {contents}"));
    let from = contents.replace("slots:", r#"source:"this",slots:"#);
    g.ok(&format!(
        r#"loot replace entity @s hotbar.2 loot {{pools:[{{rolls:1,entries:[{{type:"slots",slot_source:{from}}}]}}]}}"#
    ));
    assert_eq!(g.ada().slots[1..=2], [Some(Stack::new(item("apple"), 6)); 2]);
    assert_eq!(g.ada().slots[0], Some(before));
    // No item in a bundle may consume more than its available capacity.
    g.err(&format!("item replace entity @s {contents} with shulker_box"));
    assert_eq!(g.ada().slots[0], Some(before));
}

#[test]
fn slot_components_preserve_gaps_merge_bundles_and_load_the_crossbows_saved_bolt() {
    use voxelcraft::inventory::components::Payload;
    use voxelcraft::inventory::{stack_from_str, stack_to_string};
    let mut g = Game::new();
    let range = |component: &str| {
        format!(r#"{{type:"contents",component:"{component}",slot_source:{{type:"slot_range",slots:"hotbar.0"}}}}"#)
    };
    let slots = range("container");
    let apple = Stack::new(item("apple"), 3);
    let shulker = Stack::new(item("shulker_box"), 1).with_payload(Payload::Container(vec![None, Some(apple)]));
    g.players[0].1.inventory.slots[0] = Some(shulker);
    g.ok("item replace entity @s inventory.0 with stick");
    g.ok(&format!("item replace entity @s inventory.* from entity @s {slots}"));
    assert_eq!(g.ada().slots[9..11], [None, Some(apple)]);
    g.ok(&format!(r#"item replace entity @s {{type:"limit_slots",limit:1,slot_source:{slots}}} with stick"#));
    assert_eq!(
        voxelcraft::content::shulker_box::contents(&g.ada().slots[0].unwrap())[..2],
        [Some(Stack::new(item("stick"), 1)), Some(apple)]
    );
    g.ok("item replace entity @s hotbar.0 with bundle");
    g.ok(&format!("item fill entity @s {} with apple 4", range("bundle_contents")));
    let bundle = g.ada().slots[0].unwrap();
    assert_eq!(bundle.bundle_contents(), [Stack::new(item("apple"), 64)]);
    assert_eq!(stack_from_str(&stack_to_string(Some(bundle))), Some(Some(bundle)));

    let bolts = range("charged_projectiles");
    g.ok("item replace entity @s hotbar.0 with crossbow");
    g.ok(&format!("item replace entity @s {bolts} with spectral_arrow"));
    let bow = g.ada().slots[0].unwrap();
    assert_eq!(bow.item, voxelcraft::item::Item::CHARGED_CROSSBOW);
    assert_eq!(stack_from_str(&stack_to_string(Some(bow))), Some(Some(bow)));
    g.ok(&format!("item replace entity @s hotbar.4 from entity @s {bolts}"));
    assert_eq!(g.ada().slots[4], Some(Stack::new(item("spectral_arrow"), 1)));
    // v1.14 Track 6: `ChargedProjectiles` holds any item (it shoots as an
    // arrow), as a component of the crossbow's own.
    g.ok(&format!("item replace entity @s {bolts} with diamond"));
    let loaded = g.ada().slots[0].unwrap();
    assert_eq!(loaded.charged_projectiles(), [Stack::new(item("diamond"), 1)]);
    assert_eq!(stack_from_str(&stack_to_string(Some(loaded))), Some(Some(loaded)));
    g.ok(&format!("item override entity @s {bolts} from entity @s hotbar.7"));
    assert_eq!(g.ada().slots[0], Some(Stack::new(item("crossbow"), 1)));
}

#[test]
fn repeated_item_copies_stop_before_the_next_box_would_break_the_save_reader() {
    use voxelcraft::inventory::{stack_from_str, stack_to_string};
    let mut g = Game::new();
    g.ok("item replace entity @s hotbar.0 with shulker_box");
    let cmd = r#"item replace entity @s {type:"contents",component:"container",slot_source:{type:"slot_range",slots:"hotbar.0"}} from entity @s hotbar.0"#;
    for n in 0..64 {
        let before = g.ada().slots[0];
        let reply = g.run_as(PermissionLevel::Owners, cmd);
        if !reply.errors.is_empty() {
            assert!(n > 1, "{reply:?}");
            assert_eq!(g.ada().slots[0], before);
            assert_eq!(stack_from_str(&stack_to_string(before)), Some(before));
            return;
        }
        assert_ne!(g.ada().slots[0], before);
    }
    panic!("an unreadable box was accepted");
}

#[test]
fn replacing_a_loose_stack_twice_uses_the_last_write_even_if_the_first_cleared_it() {
    use voxelcraft::entity::Rng;
    use voxelcraft::entity::item::ItemEntity;

    let mut g = Game::new();
    g.entities.items.push(ItemEntity::new(Stack::new(Item::STICK, 1), FEET, DVec3::ZERO, 0.0, &mut Rng::new(42)));
    g.ok("item replace entity @s hotbar.1 with emerald");
    let twice = r#"[{type:"slot_range",slots:"contents"},{type:"slot_range",slots:"contents"}]"#;
    g.ok(&format!("item replace entity @e[type=item] {twice} from entity @s hotbar.*"));
    assert_eq!(g.entities.items.len(), 1);
    assert_eq!(g.entities.items[0].stack, Stack::new(Item::EMERALD, 1));
    g.ok("item replace entity @e[type=item] contents from entity @s hotbar.0");
    assert!(g.entities.items.is_empty());
}

#[test]
fn command_slot_ranges_are_passive_but_reading_items_rolls_the_addressed_block_once() {
    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    let table = r#"{LootTable:"minecraft:chests/village/village_cartographer",LootTableSeed:42L}"#;
    g.ok("setblock 10 150 10 chest");
    g.ok(&format!("data merge block 10 150 10 {table}"));
    assert!(g.ok("data get block 10 150 10").contains("LootTableSeed"));
    assert_eq!(g.ok("execute if slots block 10 150 10 container.*"), "Test passed. Count: 27");
    g.err("item replace entity @s hotbar.0 from block 10 150 10 container.27");
    g.err("item replace entity @s hotbar.0 from block 10 150 10 container.9 test:missing_modifier");
    g.ok("item replace entity @s hotbar.1 with stick");
    let first = r#"{type:"limit_slots",limit:1,slot_source:[{type:"slot_range",source:"this",slots:"hotbar.1"},{type:"slot_range",slots:"container.*"}]}"#;
    assert_eq!(g.ok(&format!("execute if items block 10 150 10 {first} stick")), "Test passed. Count: 1");
    assert!(g.world.has_container_loot(p), "enumerating and rejecting slots cannot reach items");
    g.ok("clone 10 150 10 10 150 10 12 150 10");
    let copy = p + 2 * IVec3::X;
    assert_eq!(g.world.container_loot(copy), g.world.container_loot(p));
    assert!(g.world.has_container_loot(copy));
    g.ok("item replace entity @s hotbar.0 from block 10 150 10 container.9");
    assert_eq!(g.ada().slots[0], Some(Stack::new(Item::PAPER, 2)));
    assert!(!g.world.has_container_loot(p));
    assert!(g.world.has_container_loot(copy));
    let data = g.ok("data get block 10 150 10");
    assert!(data.contains("Items") && !data.contains("LootTable"), "{data}");
    g.ok("item replace block 10 150 10 container.9 with diamond");
    assert_eq!(g.ok("execute if items block 10 150 10 container.* paper"), "Test passed. Count: 2");
    assert_eq!(g.world.chest_slot(p, 9), Some(Stack::new(Item::DIAMOND, 1)));
    let filtered =
        r#"{type:"filtered",item_filter:{items:"paper"},slot_source:{type:"slot_range",slots:"container.*"}}"#;
    assert_eq!(g.ok(&format!("execute if slots block 12 150 10 {filtered}")), "Test passed. Count: 2");
    assert!(!g.world.has_container_loot(copy));
    g.ok(&format!("data merge block 10 150 10 {table}"));
    assert!(g.world.has_container_loot(p));
    assert_eq!(g.ok("execute if items block 10 150 10 container.* paper"), "Test passed. Count: 4");
    assert!(!g.world.has_container_loot(p));
    g.ok(&format!("data merge block 10 150 10 {table}"));
    g.ok(r#"item modify block 10 150 10 container.9 {type:"minecraft:set_count",count:2,add:true}"#);
    assert!(!g.world.has_container_loot(p));
    assert_eq!(g.world.chest_slot(p, 9), Some(Stack::new(Item::PAPER, 4)));
    assert_eq!(g.world.chest_slot(p, 17), Some(Stack::new(Item::PAPER, 2)));
    g.ok(&format!("data merge block 10 150 10 {table}"));
    // SlotCollection.Limited.size takes the minimum *after* evaluating
    // the filtered size, whereas fetching one copy stops before the chest.
    let range = format!(
        r#"{{type:"limit_slots",limit:1,slot_source:[{{type:"slot_range",source:"this",slots:"hotbar.1"}},{filtered}]}}"#
    );
    g.ok(&format!("execute if items block 10 150 10 {range} stick"));
    assert!(g.world.has_container_loot(p));
    assert_eq!(g.ok(&format!("execute if slots block 10 150 10 {range}")), "Test passed. Count: 1");
    assert!(!g.world.has_container_loot(p));
}

#[test]
fn item_on_a_double_chest_only_reads_the_physical_source_or_destination_half() {
    use voxelcraft::world::{block::Facing, double_chest as dc};
    let mut g = Game::new();
    let left = IVec3::new(10, 150, 10);
    let right = left + IVec3::X;
    for (p, ty) in [(left, dc::ChestType::Left), (right, dc::ChestType::Right)] {
        g.world
            .set_block(p, dc::block(dc::ChestState { kind: dc::Kind::Plain, facing: Facing::North, ty, wet: false }));
        g.world.set_container_loot(
            p,
            Some(voxelcraft::inventory::extra::ContainerLoot {
                loot_table: "minecraft:chests/village/village_cartographer".into(),
                seed: 42,
            }),
        );
    }
    assert_eq!(g.world.container_slots(left), 54);
    assert_eq!(g.ok("execute if slots block 10 150 10 container.*"), "Test passed. Count: 27");
    g.ok("item replace entity @s hotbar.0 from block 10 150 10 container.17");
    assert_eq!(g.ada().slots[0], Some(Stack::new(Item::PAPER, 2)));
    assert!(!g.world.has_container_loot(left));
    assert!(g.world.has_container_loot(right));
    g.ok("item replace block 11 150 10 container.17 with diamond");
    assert!(!g.world.has_container_loot(right));
    assert_eq!(g.world.chest_slot(left, 17), Some(Stack::new(Item::DIAMOND, 1)));
    assert_eq!(g.world.chest_slot(left, 9), Some(Stack::new(Item::PAPER, 2)));
    assert_eq!(g.world.chest_slot(left, 27 + 17), Some(Stack::new(Item::PAPER, 2)));
}

#[test]
fn item_errors() {
    let mut g = Game::new();
    assert_eq!(
        g.err("item replace block 0 150 0 container.0 with stone"),
        "Target position 0, 150, 0 is not a container"
    );
    assert_eq!(g.err("item replace entity @s horse.0 with stone"), "The target does not have slot horse.0");
    assert_eq!(
        g.err("item replace entity @s {type:\"minecraft:empty\"} with stone"),
        "The target does not have the specified slots"
    );
    assert_eq!(
        g.err("item replace entity @s hotbar.9 with stone"),
        "Can't find element 'minecraft:hotbar.9' in registry 'minecraft:slot_source'"
    );
    assert_eq!(
        g.err("item replace block 4 150 4 container.0 from block 0 150 0 container.0"),
        "Source position 0, 150, 0 is not a container"
    );
    assert_eq!(
        g.err("item replace entity @s hotbar.0 from entity @s horse.0"),
        "The source does not have slot horse.0"
    );
    // Java 26.4: empty slots no longer leave `modify` with nothing to do.
    assert_eq!(g.ok("item modify entity @s hotbar.* voxelcraft_test:double"), "Modified 9 slot(s) on Ada");
    assert!(g.ada().slots[..9].iter().all(Option::is_none));
    assert_eq!(
        g.err("item modify entity @s {type:\"minecraft:empty\"} voxelcraft_test:double"),
        "The target does not have the specified slots"
    );
    // `replace` and `fill` still need a source slot; Java 26.4's `override`
    // takes none and empties the target slots.
    assert_eq!(
        g.err("item replace entity @s hotbar.0 from entity @s {type:\"minecraft:empty\"}"),
        "The source does not have the specified slots"
    );
    g.ok("item replace entity @s hotbar.0 with stone");
    assert_eq!(
        g.ok("item override entity @s hotbar.0 from entity @s {type:\"minecraft:empty\"}"),
        "Replaced 1 slot(s) on Ada"
    );
    assert!(g.ada().slots[0].is_none());
    assert!(g.err("item replace entity @s hotbar.0 with stone 100").starts_with("Integer must not be more than 99"));
    // Everyone below `LEVEL_GAMEMASTERS` lacks the command.
    let reply = g.run_as(PermissionLevel::All, "item replace entity @s hotbar.0 with stone");
    assert_eq!(reply.errors[0], "Unknown or incomplete command. See below for error");
}

#[test]
fn loot_targets() {
    let mut g = Game::new();
    assert_eq!(g.ok("loot give @s loot voxelcraft_test:stones"), "Dropped 2 items");
    assert_eq!(g.ada().slots.iter().flatten().map(|s| u32::from(s.count)).sum::<u32>(), 100);
    let before = g.entities.items.len();
    assert_eq!(g.ok("loot spawn ~ ~ ~ loot voxelcraft_test:stones"), "Dropped 2 items");
    assert_eq!(g.entities.items.len(), before + 2);
    g.ok("setblock 10 150 10 chest");
    assert_eq!(g.ok("loot insert 10 150 10 loot voxelcraft_test:nested"), "Dropped 10 [Stone]");
    assert_eq!(g.chest()[0], Some(Stack::new(item("stone"), 10)));
    assert_eq!(g.ok("loot replace block 10 150 10 container.5 loot voxelcraft_test:stones"), "Dropped 2 items");
    assert_eq!((g.chest()[5].unwrap().count, g.chest()[6].unwrap().count), (64, 36));
    // A count past the drops empties the rest.
    assert_eq!(g.ok("loot replace block 10 150 10 container.5 3 loot voxelcraft_test:nested"), "Dropped 3 items");
    assert_eq!((g.chest()[5].map(|s| s.count), g.chest()[6], g.chest()[7]), (Some(10), None, None));
    assert_eq!(
        g.err("loot replace block 10 150 10 container.40 loot voxelcraft_test:stones"),
        "The target does not have slot 40"
    );
    assert_eq!(g.ok("loot replace entity @s weapon.offhand loot voxelcraft_test:killed"), "Dropped 0 items");
    assert_eq!(
        g.err("loot insert 0 150 0 loot voxelcraft_test:stones"),
        "Target position 0, 150, 0 is not a container"
    );
    assert_eq!(
        g.err("loot give @s loot minecraft:nope"),
        "Can't find element 'minecraft:nope' in registry 'minecraft:loot_table'"
    );
    assert!(
        g.err("loot replace entity @s hotbar.* loot voxelcraft_test:stones")
            .starts_with("Only single slots allowed: got 'hotbar.*'")
    );
    assert!(g.err("loot replace entity @s pocket loot voxelcraft_test:stones").starts_with("Unknown slot 'pocket'"));
}

#[test]
fn loot_sources() {
    let mut g = Game::new();
    // The pack's zombie table, killed by the player running it.
    g.ok("summon zombie ~2 ~ ~");
    assert_eq!(
        g.ok("loot give @s kill @e[type=zombie,limit=1]"),
        "Dropped 1 [Emerald] from loot table minecraft:entities/zombie"
    );
    // The game's own drops where no pack overrides them.
    g.ok("summon cow ~3 ~ ~");
    assert!(g.ok("loot spawn ~ ~ ~ kill @e[type=cow,limit=1]").ends_with("from loot table minecraft:entities/cow"));
    g.ok("setblock 12 150 12 stone");
    assert_eq!(
        g.ok("loot give @s mine 12 150 12 wooden_pickaxe"),
        "Dropped 1 [Cobblestone] from loot table minecraft:blocks/stone"
    );
    assert_eq!(g.world.get_block(IVec3::new(12, 150, 12)), Some(Block::STONE), "the block stays");
    assert_eq!(g.err("loot give @s mine 0 150 0"), "Block Air has no loot table");
    // The game's chest tables by Java id.
    assert!(g.ok("loot give @s loot minecraft:chests/simple_dungeon").starts_with("Dropped"));
    // Fishing draws from the world's `gameplay/fishing` sequence.
    assert!(g.ok("loot give @s fish minecraft:gameplay/fishing 8 150 8").starts_with("Dropped 1 "));
    assert!(g.world.loot_sequences.sequences.contains_key("minecraft:gameplay/fishing"));
    let mut other = Game::new();
    other.ok("loot give @s fish minecraft:gameplay/fishing 8 150 8 mainhand");
    assert_eq!(
        g.world.loot_sequences.sequences["minecraft:gameplay/fishing"],
        other.world.loot_sequences.sequences["minecraft:gameplay/fishing"]
    );
    // A table with its own sequence draws the same in two worlds.
    let a = g.ok("loot give @s loot voxelcraft_test:weighted");
    let b = other.ok("loot give @s loot voxelcraft_test:weighted");
    assert_eq!(a, b);
}

/// The numbers `/random value 1..1000 <seq>` gives three times.
fn three_values(g: &mut Game, seq: &str) -> Vec<i32> {
    (0..3)
        .map(|_| {
            let line = g.ok(&format!("random value 1..1000 {seq}"));
            line.strip_prefix("Randomized value: ").unwrap().parse().unwrap()
        })
        .collect()
}

#[test]
fn random_values_and_rolls() {
    let mut g = Game::new();
    let v: i32 = g.ok("random value 1..6").strip_prefix("Randomized value: ").unwrap().parse().unwrap();
    assert!((1..=6).contains(&v));
    assert_eq!(g.err("random value 5..5"), "The range of the random value must be at least 1");
    assert_eq!(g.err("random value 0..2147483647"), "The range of the random value must be at most 2147483647");
    assert_eq!(g.err("random value -5.."), "The range of the random value must be at most 2147483647");
    assert_eq!(g.ok("random roll 1..6"), "");
    let Some(Output::BroadcastText(line)) = g.outputs.last() else { panic!("{:?}", g.outputs) };
    assert!(line.starts_with("Ada rolled ") && line.ends_with(" (from 1 to 6)"), "{line:?}");
    assert_eq!(line.style_at(0).insertion.as_deref(), Some("Ada"));
    assert!(line.style_at(4).insertion.is_none());
    // Everyone may draw; sequences and resets need gamemasters.
    assert!(g.run_as(PermissionLevel::All, "random value 1..6").errors.is_empty());
    let denied = g.run_as(PermissionLevel::All, "random value 1..6 voxelcraft_test:dice");
    assert_eq!(denied.errors[0], "Unknown or incomplete command. See below for error");
    assert!(!g.run_as(PermissionLevel::All, "random reset *").errors.is_empty());
}

#[test]
fn random_sequences_are_deterministic_and_reset() {
    let mut a = Game::new();
    let mut b = Game::new();
    let first = three_values(&mut a, "voxelcraft_test:dice");
    assert_eq!(first, three_values(&mut b, "voxelcraft_test:dice"), "the world seed decides");
    // Java's `RandomSequence`: Xoroshiro from the seed and the id's MD5.
    let mut expect = RandomSequences::create(a.world.generator.seed, "voxelcraft_test:dice", 0, true, true);
    assert_eq!(first, (0..3).map(|_| expect.next_int(1000) as i32 + 1).collect::<Vec<_>>());
    assert_ne!(first, three_values(&mut a, "voxelcraft_test:dice"), "it carries on");
    assert_eq!(a.ok("random reset voxelcraft_test:dice"), "Reset random sequence voxelcraft_test:dice");
    assert_eq!(three_values(&mut a, "voxelcraft_test:dice"), first);
    assert_eq!(a.ok("random reset *"), "Reset 1 random sequence(s)");
    assert_eq!(three_values(&mut a, "voxelcraft_test:dice"), first);
    // New defaults: no world seed, salt 42.
    assert_eq!(a.ok("random reset * 42 false"), "Reset 1 random sequence(s)");
    let salted = three_values(&mut a, "voxelcraft_test:dice");
    let mut expect = RandomSequences::create(a.world.generator.seed, "voxelcraft_test:dice", 42, false, true);
    assert_eq!(salted, (0..3).map(|_| expect.next_int(1000) as i32 + 1).collect::<Vec<_>>());
    a.ok("random reset voxelcraft_test:dice 7 true false");
    let mut expect = RandomSequences::create(a.world.generator.seed, "voxelcraft_test:dice", 7, true, false);
    assert_eq!(
        three_values(&mut a, "voxelcraft_test:dice"),
        (0..3).map(|_| expect.next_int(1000) as i32 + 1).collect::<Vec<_>>()
    );
}

#[test]
fn random_sequences_survive_a_save() {
    let mut g = Game::new();
    three_values(&mut g, "voxelcraft_test:dice");
    g.ok("random reset * 42 false true");
    three_values(&mut g, "voxelcraft_test:dice");
    let saved = g.world.loot_sequences.serialize();
    let loaded = RandomSequences::load(&saved).expect("the save loads");
    assert_eq!(loaded, g.world.loot_sequences);
    assert_eq!((loaded.salt, loaded.include_world_seed, loaded.include_sequence_id), (42, false, true));
    // The reloaded world draws on where the old one would have.
    let mut reloaded = Game::new();
    reloaded.world.loot_sequences = loaded;
    assert_eq!(three_values(&mut reloaded, "voxelcraft_test:dice"), three_values(&mut g, "voxelcraft_test:dice"));
    // A new sequence after the reload keeps the reset's defaults.
    assert_eq!(three_values(&mut reloaded, "voxelcraft_test:other"), three_values(&mut g, "voxelcraft_test:other"));
    // Saves from before v1.6 hold the plain map and default settings, and
    // default settings still save that way.
    let old = r#"{"minecraft:gameplay/fishing":[1,2]}"#;
    let from_old = RandomSequences::load(old).unwrap();
    assert_eq!((from_old.salt, from_old.include_world_seed, from_old.include_sequence_id), (0, true, true));
    assert_eq!(from_old.sequences["minecraft:gameplay/fishing"], Xoroshiro::from_state(1, 2));
    assert_eq!(from_old.serialize(), old);
}
