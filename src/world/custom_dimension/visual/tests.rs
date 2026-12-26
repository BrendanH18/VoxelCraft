use super::*;
use crate::music::Rules;
use crate::particles::Detail;
use crate::world::{custom_dimension::Registry, nether_biome::NetherBiome, world_type::WorldKind};
use serde_json::json;

fn inline_type(extra: Value) -> Value {
    let mut ty = json!({
        "min_y":-64, "height":384, "logical_height":384, "has_skylight":true, "has_ceiling":false,
        "has_ender_dragon_fight":false, "coordinate_scale":1.0, "ambient_light":0,
        "infiniburn":"#minecraft:infiniburn_overworld", "monster_spawn_light_level":7,
        "monster_spawn_block_light_limit":0
    });
    ty.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    ty
}

fn registry(extra: Value) -> Registry {
    let stem = json!({ "type":inline_type(extra), "generator":WorldKind::Default.to_json() });
    Registry::from_text(&json!({"sky:room":stem}).to_string()).unwrap()
}

#[test]
fn inline_defaults_are_independent_of_the_skybox_and_presets() {
    let r = registry(json!({"skybox":"end"}));
    let d = r.custom()[0];
    let v = d.visuals();
    assert!(v.inline && !v.nether_cardinal_light);
    assert_eq!(d.shape(), Dimension::Overworld);
    assert_eq!(d.skybox(), Dimension::End);
    assert_eq!(v.sky_light_factor, 1.0);
    assert_eq!(d.ambient_light_color(), [0.0; 3]);
    assert_eq!(v.cloud_color, [0.0; 4]);
    assert_eq!(v.fog_color, [0.0; 3]);
    assert_eq!(v.dripstone, Particle::Plain(Kind::WaterDrip));
    assert_eq!(v.background_music.select(false, false), None);
    assert_ne!(v, Dimension::End.visuals());
    assert_eq!(Registry::from_text(r.text()).unwrap().custom(), [d]);
    assert_ne!(registry(json!({"skybox":"end","attributes":{"visual/cloud_height":42}})).custom(), [d]);
}

#[test]
fn named_type_keeps_visual_and_audio_layers_in_the_world_snapshot() {
    use crate::datapack::{DataPacks, LoadedPack};
    let ty = inline_type(json!({
        "skybox":"none", "cardinal_light":"nether", "timelines":["moon"],
        "attributes":{
            "visual/ambient_light_color":"#234567", "visual/sky_light_factor":0.625,
            "visual/cloud_color":"#40ff0040", "visual/cloud_height":107.5,
            "audio/music_volume":0.125, "audio/ambient_sounds":{"loop":"minecraft:ambient.cave"},
            "gameplay/water_evaporates":true
        }
    }));
    let level = json!({"type":"sky:mist","generator":WorldKind::Flat(Default::default()).to_json()});
    let pack = LoadedPack::from_files(
        "file/sky",
        [
            ("sky/dimension_type/mist.json".into(), ty.to_string().into_bytes()),
            ("sky/dimension/room.json".into(), level.to_string().into_bytes()),
        ],
    );
    let text = Registry::from_packs(&DataPacks::from_packs(vec![pack])).unwrap().text().to_owned();
    let d = Registry::from_text(&text).unwrap().custom()[0];
    let v = d.visuals();
    assert!(v.inline && v.nether_cardinal_light && d.water_evaporates());
    assert!(!d.has_sun() && d.has_moon_timeline() && !d.has_day_timeline());
    assert_eq!(d.shape(), Dimension::Overworld);
    assert_eq!(d.ambient_light_color(), rgb(0x234567));
    assert_eq!(d.visual_sky_light_factor(), 0.625);
    assert_eq!(atmosphere::dimension(d).cloud_color, 0x40ff0040);
    assert_eq!(v.cloud_height, 107.5);
    assert_eq!(v.music_volume, 0.125);
    assert_eq!(v.ambient_sounds.loop_event.as_deref(), Some("ambient.cave"));
}

#[test]
fn vectors_hex_packed_colors_and_modifiers_keep_their_channels() {
    let v = Visuals::parse(&json!({"cardinal_light":"nether", "attributes":{
        "minecraft:visual/cloud_color":"#80ffeedd",
        "visual/sky_color":-1,
        "visual/sky_light_color":{"modifier":"multiply","argument":"#804020"},
        "visual/fog_color":{"modifier":"alpha_blend","argument":[1,0,0,0.25]},
        "visual/sunrise_sunset_color":{"modifier":"alpha_blend","argument":[0,0.8,1,0.5]},
        "visual/sky_light_factor":{"modifier":"alpha_blend","argument":{"value":0,"alpha":0.125}},
        "visual/night_vision_color":{"modifier":"subtract","argument":"#111111"},
        "visual/ambient_light_color":[0.2,0.4,0.6],
        "visual/block_light_tint":{"modifier":"blend_to_gray","argument":{"factor":1,"brightness":0.5}},
        "visual/cloud_height":{"modifier":"add","argument":16},
        "visual/fog_start_distance":-8,
        "visual/has_sky_occluder":{"modifier":"xor","argument":true},
        "gameplay/sky_light_level":3
    }}))
    .unwrap();
    assert!(v.nether_cardinal_light && v.has_sky_occluder);
    assert_eq!(v.cloud_color, argb(0x80ffeedd));
    assert_eq!(v.sky_color, [1.0; 3]);
    assert_eq!(v.sky_light_color, rgb(0x804020));
    assert_eq!(v.fog_color, [0.25, 0.0, 0.0]);
    assert_eq!(v.sunrise, [0.0, 0.8, 1.0, 0.5]);
    assert_eq!(v.sky_light_factor, 0.875);
    assert_eq!(v.night_vision_color, rgb(0x888888));
    assert_eq!(v.ambient_light_color, [0.2, 0.4, 0.6]);
    assert!(v.block_light_tint.iter().all(|c| (*c - 0.430_078_4).abs() < 1.0e-6));
    assert_eq!(v.cloud_height, atmosphere::CLOUD_HEIGHT + 16.0);
    assert_eq!(v.fog_start, -8.0);
}

#[test]
fn ambient_providers_and_existing_sound_events_are_resolved_at_load() {
    let v = Visuals::parse(&json!({"attributes":{
        "visual/default_dripstone_particle":{"type":"minecraft:dripping_dripstone_lava"},
        "visual/ambient_particles":{"modifier":"append","argument":[
            {"particle":{"type":"minecraft:white_ash"},"probability":0.125},
            {"particle":{"type":"dust","color":[0,1,0],"scale":1.0},"probability":0.5}
        ]},
        "audio/ambient_sounds":{"loop":"minecraft:ambient.soul_sand_valley.loop",
            "additions":{"sound":"minecraft:block.fire.ambient","tick_chance":0.25},
            "mood":{"sound":"minecraft:ambient.cave","block_search_extent":6,"offset":2.0,"tick_delay":500}},
        "audio/background_music":{
            "default":{"sound":"minecraft:music.end","min_delay":8,"max_delay":72,"replace_current_music":true},
            "creative":{"sound":"music.creative","min_delay":10,"max_delay":20},
            "underwater":{"sound":"music.under_water","min_delay":2,"max_delay":5}},
        "audio/music_volume":{"modifier":"multiply","argument":0.5},
        "audio/firefly_bush_sounds":true
    }}))
    .unwrap();
    assert_eq!(v.dripstone, Particle::Plain(Kind::LavaDrip));
    assert_eq!(v.particles[0].0, Particle::Plain(Kind::WhiteAsh));
    assert_eq!(v.particles[0].1, 0.125);
    assert!(matches!(v.particles[1].0, Particle::Detailed(Kind::Dust, Detail::Dust { .. }, None)));
    assert_eq!(v.ambient_sounds.additions[0], ("block.fire.ambient".into(), 0.25));
    assert_eq!(v.ambient_sounds.mood.as_ref().unwrap().tick_delay, 500);
    for b in NetherBiome::ALL {
        let sounds = v.ambient_sounds.in_biome(Some(b));
        assert_eq!(sounds.loop_event.as_ref().unwrap(), &format!("ambient.{}.loop", b.name()));
    }
    let default = v.background_music.select(false, false).unwrap();
    assert_eq!(default.event, "music.end");
    assert_eq!(default.rules, Rules { min: 8, max: 72, replace: true });
    assert_eq!(v.background_music.select(true, false).unwrap().event, "music.creative");
    assert_eq!(v.background_music.select(true, true).unwrap().event, "music.under_water");
    assert_eq!(v.music_volume, 0.5);
    assert!(v.firefly_bush_sounds);
}

#[test]
fn block_item_and_leaf_providers_keep_their_data_and_work_is_bounded() {
    use crate::particles::{Event, Request};
    use crate::world::block::Block;
    use glam::DVec3;
    let entry = |p: Value| json!({"particle":p,"probability":0.01});
    let particles = [
        entry(json!({"type":"block","block_state":{"id":"minecraft:stone"}})),
        entry(json!({"type":"minecraft:item","item":{"id":"minecraft:slime_ball"}})),
        entry(json!({"type":"cherry_leaves"})),
    ];
    let v = Visuals::parse(&json!({"attributes":{"visual/ambient_particles":particles}})).unwrap();
    let request = |index: usize| v.particles[index].0.request(DVec3::Y, DVec3::ZERO).unwrap();
    assert!(matches!(request(0), Request::Sprint { block: Block::STONE, .. }));
    assert!(matches!(request(1), Request::Item { item: crate::item::Item::SLIME_BALL, .. }));
    assert!(matches!(request(2), Request::Event { event: Event::Leaf, .. }));

    let too_many = vec![particles[0].clone(); 9];
    assert!(Visuals::parse(&json!({"attributes":{"visual/ambient_particles":too_many}})).is_err());
    let too_many = vec![json!({"sound":"ambient.cave","tick_chance":0.1}); 17];
    assert!(Visuals::parse(&json!({"attributes":{"audio/ambient_sounds":{"additions":too_many}}})).is_err());
}

#[test]
fn bad_attributes_name_the_offending_field() {
    for (field, value) in [
        ("visual/unknown", json!(true)),
        ("visual/sky_color", json!("#00112233")),
        ("visual/cloud_color", json!("#112233")),
        ("visual/ambient_light_color", json!("#-00001")),
        ("visual/water_fog_color", json!([0, 1])),
        ("visual/sky_light_factor", json!(1.1)),
        ("visual/fog_end_distance", json!(-1)),
        ("visual/cloud_height", json!(1.0e60)),
        ("visual/has_sky_occluder", json!({"modifier":"add","argument":true})),
        ("visual/moon_phase", json!("crescent")),
        ("visual/ambient_particles", json!([{"particle":{"type":"white_ash"},"probability":1.5}])),
        ("visual/default_dripstone_particle", json!({"type":"test:missing"})),
        ("audio/music_volume", json!({"modifier":"alpha_blend","argument":{"alpha":2,"value":1}})),
        ("audio/ambient_sounds", json!({"additions":{"tick_chance":-1,"sound":"ambient.cave"}})),
        (
            "audio/ambient_sounds",
            json!({"mood":{"tick_delay":0,"block_search_extent":8,"sound":"ambient.cave","offset":2}}),
        ),
        ("audio/background_music", json!({"default":{"sound":"music.game","min_delay":4,"max_delay":1}})),
        ("audio/background_music", json!({"default":{"sound":"custom:track","min_delay":1,"max_delay":4}})),
    ] {
        let err = Visuals::parse(&json!({"attributes":{(field):value}})).unwrap_err();
        assert!(err.contains(field), "{err}");
    }
    assert!(Visuals::parse(&json!({"cardinal_light":"end"})).is_err());
    assert!(Visuals::parse(&json!({"attributes":{"visual/fog_color":0,"minecraft:visual/fog_color":1}})).is_err());
}

impl Visuals {
    /// Inline level for the library's camera, sound and particle tests.
    pub(crate) fn test_level(extra: Value) -> Dimension {
        registry(extra).custom()[0]
    }
}

#[test]
fn rotations_brightness_and_phase_track_independent_timelines() {
    let fixed = json!({"visual/sun_angle":90, "visual/moon_angle":270, "visual/star_angle":180,
        "visual/moon_phase":"first_quarter", "visual/star_brightness":0.125});
    let level = |timelines| Visuals::test_level(json!({"attributes":fixed,"timelines":timelines}));
    let clear = atmosphere::Weather::default();
    let d = level(json!([]));
    let static_sky = atmosphere::celestials(d, 6000, 3, clear);
    assert!((static_sky.sun[0] + 1.0).abs() < 1e-6);
    assert!((static_sky.moon[0] - 1.0).abs() < 1e-6);
    assert!((static_sky.stars[1] + 1.0).abs() < 1e-6);
    assert_eq!(static_sky.phase, 6);
    assert_eq!(static_sky.brightness, 0.125);
    let moon = level(json!(["minecraft:moon"]));
    assert_eq!(atmosphere::celestials(moon, 18000, -1, clear), atmosphere::Celestials { phase: 7, ..static_sky });
    let day = level(json!(["day"]));
    let noon = atmosphere::celestials(day, 6000, 3, clear);
    assert_eq!(noon.sun, [0.0, 1.0, 0.0]);
    assert_eq!(noon.stars, [0.0, 1.0]);
    assert_eq!(noon.phase, 6);
    assert_eq!(noon.brightness, 0.125);
    let midnight = atmosphere::celestials(day, 18000, 3, clear);
    assert_eq!(midnight.brightness, 0.5);
    assert_eq!(atmosphere::celestials(day, 18000, 3, atmosphere::Weather { rain: 1.0, thunder: 1.0 }).brightness, 0.0);
    assert!(!d.firefly_bush_sounds(12600));
    assert!(!day.firefly_bush_sounds(12599));
    assert!(day.firefly_bush_sounds(12600) && day.firefly_bush_sounds(23400));
    assert!(!day.firefly_bush_sounds(23401));
    let constant = Visuals::test_level(
        json!({"attributes":{"audio/firefly_bush_sounds":true},"timelines":"#minecraft:in_overworld"}),
    );
    assert!(constant.firefly_bush_sounds(6000));
}
