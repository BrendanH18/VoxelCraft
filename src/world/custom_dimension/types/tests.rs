use serde_json::json;

use super::*;
use crate::datapack::{DataPacks, LoadedPack};
use crate::entity::Rng;
use crate::simulation::{lighting::SpawnLight, sleep};
use crate::world::custom_dimension::Registry;
use crate::world::world_type::WorldKind;

fn inline() -> Value {
    json!({
        "min_y": -64, "height": 384, "logical_height": 128, "coordinate_scale": 3.5,
        "has_ceiling": false, "has_skylight": true, "has_ender_dragon_fight": false,
        "ambient_light": 0.125, "infiniburn": "#minecraft:infiniburn_end",
        "monster_spawn_block_light_limit": 2, "monster_spawn_light_level": 7
    })
}

fn stem(rules: &Value) -> Value {
    json!({"type":rules, "generator":WorldKind::Default.to_json()})
}

fn level(rules: &Value) -> Dimension {
    let text = json!({"test:layer":stem(rules)}).to_string();
    Registry::from_text(&text).unwrap().custom()[0]
}

#[test]
fn a_named_type_resolves_before_publication_and_round_trips_as_inline_rules() {
    let mut v = inline();
    v["default_clock"] = json!("minecraft:the_end");
    v["timelines"] = json!(["minecraft:day", "villager_schedule"]);
    v["attributes"] = json!({
        "minecraft:gameplay/fast_lava": {"modifier":"xor","argument":true},
        "gameplay/water_evaporates": true,
        "gameplay/piglins_zombify": false,
        "gameplay/can_start_raid": false,
        "gameplay/respawn_anchor_works": true,
        "gameplay/snow_golem_melts": true,
        "gameplay/sky_light_level": {"modifier":"alpha_blend","argument":{"value":5.0,"alpha":0.5}}
    });
    let pack = LoadedPack::from_files(
        "file/types",
        [
            ("test/dimension_type/rules.json".into(), v.to_string().into_bytes()),
            ("test/dimension/layer.json".into(), stem(&json!("test:rules")).to_string().into_bytes()),
        ],
    );
    let registry = Registry::from_packs(&DataPacks::from_packs(vec![pack])).unwrap();
    let d = registry.custom()[0];
    assert_eq!(d, level(&v));
    assert_eq!(Registry::from_text(registry.text()).unwrap().custom(), &[d]);
    assert_eq!(d.default_clock(), Some(Clock::End));
    assert!(d.has_day_timeline() && !d.has_moon_timeline() && d.can_have_weather());
    assert_eq!(d.logical_height(), 128);
    assert_eq!(d.coordinate_scale(), 3.5);
    assert_eq!(d.ambient_light(), 0.125);
    assert!(d.fast_lava() && d.water_evaporates() && d.respawn_anchor_works());
    assert!(!d.gameplay().can_start_raid && !d.gameplay().piglins_zombify && d.gameplay().snow_golem_melts);
    assert_eq!(d.gameplay().sky_light_level, 10.0);
    assert_eq!(SpawnLight::for_dimension(d, 6000, 0., 0.).sky_darken, 5);
    assert_eq!(SpawnLight::for_dimension(d, 18000, 0., 0.).sky_darken, 12);
    assert!(d.infiniburn(Block::BEDROCK));
}

#[test]
fn daylight_weather_and_fixed_time_are_independent() {
    let overworld = level(&json!("minecraft:overworld"));
    let caves = level(&json!("overworld_caves"));
    assert!(overworld.can_have_weather() && !caves.can_have_weather());
    assert!(caves.has_day_timeline() && caves.has_skylight() && caves.has_ceiling());
    assert_eq!(SpawnLight::for_dimension(caves, 18000, 0., 0.), SpawnLight::NIGHT);
    assert_eq!(SpawnLight::for_dimension(caves, 6000, 1., 1.), SpawnLight::DAY);
    assert_eq!(SpawnLight::for_dimension(overworld, 6000, 1., 1.).monster_darken, 10);
    let mut v = inline();
    let plain = level(&v);
    assert!(!plain.has_day_timeline() && plain.can_have_weather());
    assert_eq!(plain.default_clock(), None);
    assert_eq!(SpawnLight::for_dimension(plain, 18000, 0., 0.), SpawnLight::DAY);
    assert!(sleep::is_dark(plain, 6000, 1., 1.));
    v["has_fixed_time"] = true.into();
    v["timelines"] = "#minecraft:in_overworld".into();
    let fixed = level(&v);
    assert!(fixed.has_moon_timeline() && fixed.has_fixed_time());
    assert_eq!(SpawnLight::for_dimension(fixed, 18000, 0., 0.), SpawnLight::NIGHT);
    assert!(!sleep::is_dark(fixed, 18000, 0., 0.));
    assert!(!fixed.is_bright_outside(0) && !fixed.is_dark_outside(15));
    assert!(plain.is_bright_outside(3) && !plain.is_bright_outside(4));
    assert!(!plain.is_dark_outside(3) && plain.is_dark_outside(4));
    v["has_skylight"] = false.into();
    assert!(!level(&v).can_have_weather());
}

#[test]
fn bed_rules_and_explicit_infiniburn_sets_do_not_inherit_a_skybox() {
    let mut v = inline();
    v["skybox"] = json!("none");
    v["infiniburn"] = json!(["stone", "minecraft:bedrock"]);
    v["attributes"] = json!({
        "gameplay/bed_rule": {"can_sleep":"always","can_set_spawn":"when_dark"},
        "gameplay/straw_bed_rule": {"can_sleep":"never","can_set_spawn":"always", "error_message":{"text":"No rest"}}
    });
    let d = level(&v);
    assert!(!d.fast_lava() && !d.respawn_anchor_works() && d.bed_works());
    assert!(d.bed_rule(false).can_sleep(false));
    assert!(!d.can_respawn_at_bed(false, 3) && d.can_respawn_at_bed(false, 4));
    assert!(!d.bed_rule(true).can_sleep(true) && d.can_respawn_at_bed(true, 0));
    assert_eq!(d.bed_rule(true).error_message.as_deref(), Some("No rest"));
    assert!(d.infiniburn(Block::STONE) && d.infiniburn(Block::BEDROCK));
    assert!(!d.infiniburn(Block::NETHERRACK));
    v["infiniburn"] = json!("minecraft:magma_block");
    assert!(level(&v).infiniburn(Block::MAGMA));
    v["infiniburn"] = json!([]);
    assert!(!level(&v).infiniburn(Block::MAGMA));
}

#[test]
fn end_weather_uses_the_level_key_beds_and_timelines_use_the_type() {
    let text = json!({"test:end":{
        "type":"minecraft:the_end",
        "generator":{"type":"noise","settings":"end","biome_source":{"type":"the_end"}}
    }})
    .to_string();
    let d = Registry::from_text(&text).unwrap().custom()[0];
    assert!(d.can_have_weather() && !Dimension::End.can_have_weather());
    assert!(d.has_skylight() && d.has_fixed_time() && d.has_ender_dragon_fight());
    assert!(!d.has_day_timeline() && !d.has_moon_timeline());
    assert_eq!(d.default_clock(), Some(Clock::End));
    assert_eq!(SpawnLight::for_dimension(d, 18000, 0., 0.), SpawnLight::DAY);
    assert_eq!(SpawnLight::for_dimension(d, 18000, 1., 1.).monster_darken, 10);
    assert!(!sleep::is_dark(d, 18000, 1., 1.));
    assert!(!d.bed_works() && !d.respawn_anchor_works());
    assert!(d.bed_rule(false).destroy_on_use && d.bed_rule(true).destroy_on_use);

    let mut world = flat(d);
    let p = glam::IVec3::new(4, 64, 4);
    assert!(!world.increased_fire_burnout_at(p) && !world.snow_golem_melts_at(p));
    world.biome_edits.set_block(p, "desert");
    assert!(!world.increased_fire_burnout_at(p) && world.snow_golem_melts_at(p));
    world.biome_edits.set_block(p, "swamp");
    assert!(world.increased_fire_burnout_at(p) && !world.snow_golem_melts_at(p));
}

#[test]
fn coordinate_scale_accepts_both_java_double_range_endpoints() {
    let mut rules = inline();
    for endpoint in [f64::from(1e-5f32), 3e7] {
        rules["coordinate_scale"] = json!(endpoint);
        assert_eq!(DimensionType::parse(&rules).unwrap().scale, endpoint);
    }
}

#[test]
fn invalid_types_name_the_bad_field_and_level() {
    for (name, value) in [
        ("coordinate_scale", json!(0.0)),
        ("coordinate_scale", json!(30000001)),
        ("height", json!(385)),
        ("min_y", json!(-63)),
        ("min_y", json!(2032)),
        ("height", json!(4064)),
        ("logical_height", json!(385)),
        ("has_skylight", json!("true")),
        ("has_fixed_time", json!(null)),
        ("has_ceiling", json!(1)),
        ("has_ender_dragon_fight", json!(null)),
        ("monster_spawn_light_level", json!(16)),
        ("monster_spawn_block_light_limit", json!(-1)),
        ("infiniburn", json!("#test:unknown")),
        ("infiniburn", json!("##minecraft:logs")),
        ("infiniburn", json!("minecraft:minecraft:stone")),
        ("infiniburn", json!(["#minecraft:infiniburn_end"])),
        ("default_clock", json!("foo:clock")),
        ("timelines", json!(["foo:day"])),
        ("skybox", json!("nether")),
        ("cardinal_light", json!("end")),
        ("ambient_light", json!(null)),
        ("attributes", json!({"gameplay/bed_rule":{"can_sleep":"never"}})),
        ("attributes", json!({"gameplay/sky_light_level":16})),
        ("attributes", json!({"gameplay/not_a_rule":true})),
        ("attributes", json!({"gameplay/fast_lava":{"modifier":"add","argument":true}})),
        ("attributes", json!({"minecraft:gameplay/fast_lava":true,"gameplay/fast_lava":false})),
        ("attributes", json!({"gameplay/natural_mob_spawns":{}})),
        ("ultrawarm", json!(true)),
    ] {
        let mut v = inline();
        v[name] = value;
        let text = json!({"test:bad":stem(&v)}).to_string();
        let error = Registry::from_text(&text).unwrap_err();
        assert!(error.contains("test:bad") && error.contains(name), "{name} in {v}: {error}");
    }
    let mut v = inline();
    v["height"] = 256.into();
    let err = Registry::from_text(&json!({"test:height":stem(&v)}).to_string()).unwrap_err();
    assert!(err.contains("generator") && err.contains("height"), "{err}");
    let bad = LoadedPack::from_files("file/bad", [("test/dimension_type/unreferenced.json".into(), b"{}".to_vec())]);
    let err = Registry::from_packs(&DataPacks::from_packs(vec![bad])).unwrap_err();
    assert!(err.contains("test:unreferenced") && err.contains("min_y"), "{err}");
}

#[test]
fn light_providers_have_checked_bounds_and_include_the_endpoints() {
    let mut rng = Rng::new(817);
    for provider in [
        json!({"type":"minecraft:uniform","min_inclusive":2,"max_inclusive":4}),
        json!({"type":"biased_to_bottom","min_inclusive":2,"max_inclusive":4}),
        json!({"type":"very_biased_to_bottom","min_inclusive":2,"max_inclusive":4}),
        json!({"type":"trapezoid","min":2,"max":4,"plateau":0}),
        json!({"type":"trapezoid","min":2,"max":4,"plateau":-2}),
        json!({"type":"clamped_normal","min_inclusive":2,"max_inclusive":4,"mean":3,"deviation":2}),
        json!({"type":"clamped","min_inclusive":2,"max_inclusive":4,
            "source":{"type":"uniform","min_inclusive":-10,"max_inclusive":20}}),
        json!({"type":"weighted_list","distribution":[
            {"data":2,"weight":1},{"data":{"type":"constant","value":4},"weight":2}
        ]}),
    ] {
        let provider = LightTest::parse(&provider).unwrap();
        let draws = (0..1000).map(|_| provider.sample(&mut rng)).collect::<Vec<_>>();
        assert_eq!((*draws.iter().min().unwrap(), *draws.iter().max().unwrap()), (2, 4));
    }
    for bad in [
        json!(0.5),
        json!(-1),
        json!({"type":"foo:uniform"}),
        json!({"type":"uniform","min_inclusive":0,"max_inclusive":16}),
        json!({"type":"uniform","min_inclusive":1,"max_inclusive":0}),
        json!({"type":"weighted_list","distribution":[{"data":1,"weight":0}]}),
        json!({"type":"trapezoid","min":2,"max":3,"plateau":4}),
        json!({"type":"trapezoid","min":2,"max":3,"plateau":-4}),
    ] {
        assert!(LightTest::parse(&bad).is_err(), "{bad}");
    }
}

fn flat(dimension: Dimension) -> crate::world::World {
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    let mut world =
        crate::world::World::new_headless(Arc::new(Generator::for_dimension(10, dimension)), Default::default(), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            world.load_test_column(glam::IVec2::new(x, z), 63);
        }
    }
    world.update_block_light();
    world
}

#[test]
fn propagated_sky_water_buckets_sponges_and_lava_obey_independent_rules() {
    use crate::entity::MobWorld;
    use crate::survival_items::bucket;
    use crate::world::{block::Fluid, overworld_blocks as ob};
    use glam::IVec3;

    let mut rules = inline();
    rules["has_ceiling"] = true.into();
    rules["attributes"] = json!({
        "gameplay/water_evaporates":true, "gameplay/fast_lava":true, "gameplay/snow_golem_melts":true
    });
    let mut world = flat(level(&rules));
    let at = IVec3::new(4, 64, 4);
    assert_eq!(world.sky_light(at), Some(15), "a ceiling can still admit skylight");
    assert_eq!(world.sky_light(at - IVec3::Y), Some(0));
    assert!(world.snow_golem_melts(at));
    assert_eq!(bucket::empty_at(&mut world, at, Block::WATER, None), Some(bucket::Effect::Evaporated { at }));
    assert_eq!(world.get_block(at), Some(Block::AIR));
    world.set_block(at, ob::WET_SPONGE);
    assert_eq!(world.get_block(at), Some(ob::SPONGE));
    let flow = world.flow_of(Fluid::Lava);
    assert_eq!((flow.every, flow.slope, flow.drop_off), (2, 4, 1));

    rules["has_skylight"] = false.into();
    rules["attributes"] = json!({});
    let mut world = flat(level(&rules));
    assert_eq!(world.sky_light(at), Some(0));
    assert_eq!(
        bucket::empty_at(&mut world, at, Block::WATER, None),
        Some(bucket::Effect::Poured { at, fluid: Block::WATER })
    );
    assert_eq!(world.get_block(at), Some(Block::WATER));
    let flow = world.flow_of(Fluid::Lava);
    assert_eq!((flow.every, flow.slope, flow.drop_off), (6, 2, 2));
}

#[test]
fn anchors_charge_anywhere_then_set_spawn_or_explode_according_to_type() {
    use crate::entity::Entities;
    use crate::inventory::{Inventory, Stack};
    use crate::player::Player;
    use crate::rules::GameMode;
    use crate::world::utilities::{
        interact::{Effect, use_block},
        respawn_anchor,
    };
    use glam::IVec3;

    let at = IVec3::new(4, 64, 4);
    let player = Player::new((at + IVec3::Z).as_dvec3());
    for works in [true, false] {
        let mut rules = inline();
        rules["attributes"] = json!({"gameplay/respawn_anchor_works":works});
        let mut world = flat(level(&rules));
        let mut entities = Entities::new(4);
        let mut inventory = Inventory::default();
        let mut interact = |world: &mut crate::world::World, inventory: &mut Inventory| {
            use_block(world, &mut entities, &player, inventory, 0, GameMode::Survival, at, IVec3::Y)
        };
        world.set_block(at, respawn_anchor(0));
        assert_eq!(interact(&mut world, &mut inventory), None);
        inventory.slots[0] = Some(Stack::new(Block::GLOWSTONE, 1));
        assert_eq!(interact(&mut world, &mut inventory), Some(Effect::AnchorCharged));
        assert!(inventory.slots[0].is_none());
        assert_eq!(world.get_block(at), Some(respawn_anchor(1)));
        assert_eq!(world.anchor_respawn(at).is_some(), works);
        if works {
            assert_eq!(interact(&mut world, &mut inventory), Some(Effect::AnchorSpawn));
            assert_eq!(world.get_block(at), Some(respawn_anchor(1)));
            assert!(world.use_anchor_respawn(at).is_some());
            assert_eq!(world.get_block(at), Some(respawn_anchor(0)));
        } else {
            assert_eq!(interact(&mut world, &mut inventory), Some(Effect::AnchorExploded));
            assert_eq!(world.get_block(at), Some(Block::AIR));
        }
    }
}

#[test]
fn day_tracks_apply_modifiers_on_top_of_static_attributes() {
    use crate::entity::villager::Activity;
    use crate::world::bees::rest_time;

    let mut rules = inline();
    rules["attributes"] = json!({
        "gameplay/turtle_egg_hatch_chance":0.125,"gameplay/cat_waking_up_gift_chance":0.25,
        "gameplay/baby_villager_activity":"minecraft:play","gameplay/villager_activity":"work"
    });
    let plain = level(&rules);
    assert_eq!(plain.villager_activity(18000, true), Activity::Play);
    assert_eq!(plain.villager_activity(18000, false), Activity::Work);
    assert_eq!(plain.turtle_hatch_chance(21500), 0.125);
    assert_eq!(plain.cat_gift_chance(0), 0.25);
    assert!(!rest_time(plain, 18000) && !plain.monsters_burn(6000));
    rules["timelines"] = json!(["minecraft:day", "minecraft:villager_schedule"]);
    let day = level(&rules);
    assert!(day.monsters_burn(12541) && !day.monsters_burn(12542));
    assert!(rest_time(day, 23459) && !rest_time(day, 23460));
    assert_eq!(day.villager_activity(18000, false), Activity::Rest);
    assert_eq!(day.villager_activity(18000, true), Activity::Rest);
    assert_eq!(day.turtle_hatch_chance(21061), 0.125);
    assert_eq!(day.turtle_hatch_chance(21062), 1.0);
    assert_eq!(day.turtle_hatch_chance(21905), 0.125);
    assert_eq!(day.cat_gift_chance(361), 0.7);
    assert_eq!(day.cat_gift_chance(362), 0.25);
    assert_eq!(day.cat_gift_chance(23667), 0.7);
    rules["attributes"]["gameplay/monsters_burn"] = true.into();
    rules["attributes"]["gameplay/bees_stay_in_hive"] = true.into();
    let force = level(&rules);
    assert!(force.monsters_burn(18000) && rest_time(force, 6000));
}

#[test]
fn zero_logical_height_has_no_portal_or_chorus_landing() {
    use crate::{content::chorus, physics::Shape};
    use glam::IVec3;

    let mut v = inline();
    assert_eq!(level(&v).chorus_bounds(), Some((-64.0, 63.0)));
    v["logical_height"] = 0.into();
    let d = level(&v);
    assert_eq!(d.chorus_bounds(), None);
    let mut world = flat(d);
    let at = IVec3::new(4, 64, 4);
    assert!(world.create_portal(at, true).is_none());
    let landing = chorus::teleport_target(&world, at.as_dvec3(), Shape::new(0.3, 1.8), &mut || 0.5, &|_, _| false);
    assert!(landing.is_none());
}

#[test]
fn an_explicit_infiniburn_floor_and_the_portal_piglin_switch_work_in_the_world() {
    use glam::IVec3;

    let mut v = inline();
    v["infiniburn"] = json!(["minecraft:stone"]);
    for enabled in [false, true] {
        v["attributes"] = json!({"gameplay/nether_portal_spawns_piglin":enabled});
        let mut world = flat(level(&v));
        let at = IVec3::new(4, 64, 4);
        world.set_block(at - IVec3::Y, Block::STONE);
        world.set_block(at, Block::fire(15));
        world.tick_fire_block(at, 15);
        assert!(world.get_block(at).is_some_and(Block::is_fire));
        for _ in 0..16000 {
            world.tick_portal(at);
        }
        assert_eq!(!world.portal_piglins.is_empty(), enabled);
    }
}

#[test]
fn pack_infiniburn_is_expanded_for_named_and_inline_types_before_guest_transfer() {
    let mut v = inline();
    v["infiniburn"] = json!("#test:hot");
    let lower = LoadedPack::from_files(
        "file/lower",
        [
            ("test/tags/block/hot.json".into(), json!({"values":["#test:ground", "stone"]}).to_string().into_bytes()),
            ("test/tags/block/ground.json".into(), json!({"values":["dirt"]}).to_string().into_bytes()),
        ],
    );
    let upper = LoadedPack::from_files("file/upper", [
        ("test/dimension_type/rules.json".into(), v.to_string().into_bytes()),
        ("test/dimension/inline.json".into(),stem(&v).to_string().into_bytes()),
        ("test/dimension/named.json".into(),stem(&json!("test:rules")).to_string().into_bytes()),
        ("test/tags/block/ground.json".into(),json!({"replace":true,"values":["minecraft:bedrock"]}).to_string().into_bytes()),
        ("test/tags/block/hot.json".into(),json!({"values":[
            "stone","magma_block","#test:ground",{"id":"test:missing","required":false},{"id":"#test:absent","required":false}
        ]}).to_string().into_bytes()),
    ]);
    let host = Registry::from_packs(&DataPacks::from_packs(vec![lower, upper])).unwrap();
    let text = host.text();
    assert!(!text.contains("#test:") && !text.contains("test:rules"));
    let guest = Registry::from_text(text).unwrap();
    assert_eq!(guest.custom(), host.custom());
    assert_eq!(guest.custom().len(), 2);
    for &d in guest.custom() {
        assert!(d.infiniburn(Block::BEDROCK) && d.infiniburn(Block::STONE) && d.infiniburn(Block::MAGMA));
        assert!(!d.infiniburn(Block::DIRT) && !d.infiniburn(Block::NETHERRACK));
    }
    let data: Value = serde_json::from_str(text).unwrap();
    for id in ["test:inline", "test:named"] {
        assert_eq!(
            data[id]["type"]["infiniburn"],
            json!(["minecraft:bedrock", "minecraft:magma_block", "minecraft:stone"])
        );
    }
}

#[test]
fn bad_infiniburn_tags_fail_before_publication_and_name_the_reference() {
    let mut v = inline();
    v["infiniburn"] = json!("#test:hot");
    let check = |bytes: Vec<u8>| {
        let pack = LoadedPack::from_files(
            "file/bad",
            [
                ("test/dimension_type/flame.json".into(), v.to_string().into_bytes()),
                ("test/tags/block/hot.json".into(), bytes),
                ("test/tags/block/nested.json".into(), json!({"values":["#test:hot"]}).to_string().into_bytes()),
            ],
        );
        Registry::from_packs(&DataPacks::from_packs(vec![pack])).unwrap_err()
    };
    for (tag, why) in [
        (json!({"values":["test:unknown_block"]}), "unknown block test:unknown_block"),
        (
            json!({"values":[{"id":"#test:lost","required":false},"#test:lost"]}),
            "missing required block tag #test:lost",
        ),
        (json!({"values":["#test:nested"]}), "recursive block tag"),
        (json!({"values":[{"id":"#test:hot","required":false}]}), "recursive block tag"),
        (json!({"values":["INVALID"]}), "invalid block tag"),
    ] {
        let err = check(tag.to_string().into_bytes());
        assert!(
            err.contains("dimension_type test:flame") && err.contains("infiniburn #test:hot") && err.contains(why),
            "{err}"
        );
    }
    let err = check(vec![b' '; crate::world::custom_dimension::MAX_TEXT + 1]);
    assert!(err.contains("block tag #test:hot exceeds"), "{err}");
}

#[test]
fn guest_snapshot_limit_applies_after_expanding_shared_tags() {
    use crate::world::custom_dimension::{MAX_CUSTOM, MAX_TEXT};

    let mut rules = inline();
    rules["infiniburn"] = json!("#test:hot");
    let ids = crate::java_registry::registry_names()["blocks"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, value)| value.is_string())
        .map(|(key, _)| key)
        .take(400)
        .collect::<Vec<_>>();
    let tag = json!({"values":ids}).to_string().into_bytes();
    assert!(tag.len() < MAX_TEXT);
    let mut files = vec![
        ("test/dimension_type/rules.json".into(), rules.to_string().into_bytes()),
        ("test/tags/block/hot.json".into(), tag),
    ];
    for i in 0..MAX_CUSTOM {
        files.push((format!("test/dimension/level{i}.json"), stem(&json!("test:rules")).to_string().into_bytes()));
    }
    let pack = LoadedPack::from_files("file/oversize", files);
    let error = Registry::from_packs(&DataPacks::from_packs(vec![pack])).unwrap_err();
    assert!(error.contains("definitions exceed"), "{error}");
}

#[test]
fn overrides_check_the_range_and_modifiers_clamp_only_after_day_and_weather() {
    let mut v = inline();
    v["timelines"] = json!(["day"]);
    for bad in [
        json!(30),
        json!({"modifier":"override","argument":30}),
        json!({"modifier":"alpha_blend","argument":{"value":30,"alpha":1.1}}),
        json!({"modifier":"alpha_blend","argument":{"value":5,"alpha":-0.1}}),
    ] {
        v["attributes"] = json!({"gameplay/sky_light_level":bad});
        let err = DimensionType::parse(&v).unwrap_err();
        assert!(err.contains("sky_light_level"), "{err}");
    }
    for valid in [
        json!({"modifier":"alpha_blend","argument":30}),
        json!({"modifier":"alpha_blend","argument":{"value":30}}),
        json!({"modifier":"alpha_blend","argument":{"value":45,"alpha":0.5}}),
        json!({"modifier":"multiply","argument":2}),
    ] {
        v["attributes"] = json!({"gameplay/sky_light_level":valid});
        let d = level(&v);
        assert_eq!(d.gameplay().sky_light_level, 30.0);
        assert_eq!(SpawnLight::for_dimension(d, 6000, 0., 0.), SpawnLight::DAY);
        assert_eq!(SpawnLight::for_dimension(d, 6000, 1., 0.), SpawnLight::DAY);
        assert_eq!(SpawnLight::for_dimension(d, 18000, 0., 0.).sky_darken, 7);
    }
}

#[test]
fn a_builtin_tag_with_a_replaced_child_is_frozen_for_the_guest() {
    let vanilla = LoadedPack::from_files(
        crate::datapack::VANILLA,
        [
            (
                "minecraft/tags/block/infiniburn_end.json".into(),
                json!({"values":["#infiniburn_overworld","bedrock"]}).to_string().into_bytes(),
            ),
            (
                "minecraft/tags/block/infiniburn_overworld.json".into(),
                json!({"values":["netherrack","magma_block"]}).to_string().into_bytes(),
            ),
        ],
    );
    let pack = LoadedPack::from_files(
        "file/replacement",
        [
            ("test/dimension/hot.json".into(), stem(&inline()).to_string().into_bytes()),
            (
                "minecraft/tags/block/infiniburn_overworld.json".into(),
                json!({"replace":true,"values":["stone"]}).to_string().into_bytes(),
            ),
        ],
    );
    let host = Registry::from_packs(&DataPacks::from_packs(vec![vanilla, pack])).unwrap();
    assert!(!host.text().contains("#minecraft:infiniburn_end"));
    let guest = Registry::from_text(host.text()).unwrap();
    let level = guest.custom()[0];
    assert!(level.infiniburn(Block::STONE) && level.infiniburn(Block::BEDROCK));
    assert!(!level.infiniburn(Block::NETHERRACK) && !level.infiniburn(Block::MAGMA));
}
