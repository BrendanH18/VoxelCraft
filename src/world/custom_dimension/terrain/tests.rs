use serde_json::{Value, json};

use super::*;
use crate::world::custom_dimension::Registry;

fn noise(settings: &str, source: Value) -> Value {
    json!({"type":"minecraft:noise", "settings": settings, "biome_source":source})
}

fn entry(id: &str, temperature: Value) -> Value {
    json!({"biome":id, "parameters":{
        "temperature":temperature, "humidity":0, "continentalness":0, "erosion":0, "depth":0, "weirdness":0, "offset":0
    }})
}

fn multi(entries: Value) -> Value {
    json!({"type":"multi_noise", "biomes":entries})
}

#[test]
fn fixed_and_variable_sources_check_their_terrain_families() {
    for b in Biome::ALL {
        let fixed = json!({"type":"minecraft:fixed","biome":format!("minecraft:{}", b.name())});
        let checker = json!({"type":"checkerboard","biomes":b.name()});
        let parameters = multi(json!([entry(b.name(), json!(0))]));
        for (settings, shape, compatible) in [
            ("overworld", Dimension::Overworld, b.is_overworld()),
            ("large_biomes", Dimension::Overworld, b.is_overworld()),
            ("amplified", Dimension::Overworld, b.is_overworld()),
            ("nether", Dimension::Nether, b.nether().is_some()),
            ("end", Dimension::End, b.is_end()),
        ] {
            let parse = |s: &Value| Terrain::parse(&noise(settings, s.clone()));
            let parsed = parse(&fixed);
            if shape == Dimension::Overworld || compatible {
                let t = parsed.unwrap();
                assert_eq!(t.shape, shape);
                if settings == "overworld" {
                    assert_eq!(t.kind, WorldKind::SingleBiome(b.into()));
                } else {
                    assert_eq!(t.fixed(), Some(b));
                }
            } else {
                assert!(parsed.is_err());
            }
            for source in [&checker, &parameters] {
                let parsed = parse(source);
                if compatible {
                    assert_eq!(parsed.unwrap().possible(), [b]);
                } else {
                    assert!(parsed.is_err());
                }
            }
        }
    }
}

#[test]
fn checkerboard_quarts_match_the_26_4_1_server() {
    // CheckerboardColumnBiomeSource.getNoiseBiome(qx, 0, -1).
    let xs = [-65, -17, -16, -5, -1, 0, 1, 4, 15, 16, 63, 64];
    let cases = [
        (0, [0, 0, 1, 0, 1, 2, 2, 0, 2, 0, 2, 0]),
        (2, [0, 0, 1, 1, 1, 2, 2, 2, 2, 0, 2, 0]),
        (29, [1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2]),
        (30, [0, 0, 1, 0, 1, 2, 0, 0, 2, 0, 2, 0]),
        (31, [2, 2, 0, 2, 1, 2, 2, 1, 0, 1, 0, 1]),
        (61, [1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2]),
        (62, [0, 0, 1, 0, 1, 2, 0, 0, 2, 0, 2, 0]),
    ];
    let source = json!({"type":"minecraft:checkerboard","biomes":["plains","minecraft:desert","taiga"]});
    let default = Terrain::parse(&noise("overworld", source.clone())).unwrap();
    for (scale, indices) in cases {
        let mut v = source.clone();
        v["scale"] = scale.into();
        let parsed = Terrain::parse(&noise("overworld", v)).unwrap();
        if scale == 2 {
            assert_eq!(parsed, default);
        }
        for (qx, index) in xs.into_iter().zip(indices) {
            assert_eq!(
                parsed.sample(qx, -1, || unreachable!()),
                [Biome::Plains, Biome::Desert, Biome::Taiga][index],
                "scale {scale}, x {qx}"
            );
        }
    }
}

#[test]
fn multi_noise_quantizes_before_comparing_half_open_ranges_and_offsets() {
    let mut left = entry("plains", json!([-2, 0]));
    let mut right = entry("desert", json!({"min":0,"max":2}));
    let select = |a: &Value, b: &Value, t: f32| {
        let list = Terrain::parse(&noise("overworld", multi(json!([a, b])))).unwrap();
        list.sample(0, 0, || [t, 0., 0., 0., 0., 0.])
    };
    assert_eq!(select(&left, &right, -0.00019), Biome::Plains);
    assert_eq!(select(&left, &right, -0.0000999), Biome::Desert);
    assert_eq!(select(&left, &right, 0.), Biome::Desert);
    left["parameters"]["temperature"] = json!(-0.25);
    right["parameters"]["temperature"] = json!(0.25);
    assert_eq!(select(&left, &right, -0.0001), Biome::Plains);
    assert_eq!(select(&left, &right, 0.), Biome::Desert);
    right["parameters"]["offset"] = json!(0.2);
    assert_eq!(select(&left, &right, 0.), Biome::Plains);
    assert_eq!(select(&left, &right, 0.25), Biome::Desert);
}

#[test]
fn multi_noise_index_matches_a_server_probe_with_39_entries() {
    let entries = (0..39)
        .map(|i| {
            let mut row = entry(Biome::ALL[i].name(), json!((i as i32 % 7 - 3) as f32 * 0.15));
            row["parameters"]["humidity"] = json!((i as i32 / 7 - 3) as f32 * 0.125);
            row
        })
        .collect();
    let terrain = Terrain::parse(&noise("overworld", multi(Value::Array(entries)))).unwrap();
    let expected = [35, 35, 36, 30, 30, 24, 18, 18, 12, 6, 6];
    for (i, expected) in (-5..=5).zip(expected) {
        let sample = [i as f32 * 0.11, -(i as f32) * 0.08, 0., 0., 0., 0.];
        assert_eq!(terrain.sample(0, 0, || sample), Biome::ALL[expected]);
    }
}

#[test]
fn invalid_sources_name_the_level_and_the_offending_field() {
    let bad = |generator: Value, field: &str| {
        let text = json!({"maps:maze":{"type":"overworld","generator":generator}}).to_string();
        let error = Registry::from_text(&text).unwrap_err();
        assert!(
            error.contains("maps:maze") && error.contains("generator") && error.contains(field),
            "missing {field} in {error}"
        );
    };
    let fixed = json!({"type":"fixed","biome":"plains"});
    let valid = entry("plains", json!(0));
    for (settings, source, field) in [
        ("overworld", json!(null), "biome_source"),
        ("overworld", json!({"type":"custom:fixed","biome":"plains"}), "custom:fixed"),
        ("overworld", json!({"type":"fixed","biome":"extra:plain"}), "extra:plain"),
        ("overworld", json!({"type":"fixed","biome":"plains","biomes":["plains"]}), "biomes"),
        ("overworld", json!({"type":"multi_noise","preset":"nether"}), "preset"),
        ("nether", json!({"type":"multi_noise","preset":"nether","biomes":[]}), "preset"),
        ("nether", json!({"type":"multi_noise","preset":"nether","seed":12}), "seed"),
        ("end", json!({"type":"the_end","biome":"end_highlands"}), "biome"),
        ("overworld", json!({"type":"the_end"}), "the_end"),
        ("overworld", json!({"type":"multi_noise"}), "biomes"),
        ("overworld", json!({"type":"checkerboard","biomes":[]}), "biomes"),
        ("overworld", json!({"type":"checkerboard","biomes":"#minecraft:is_ocean"}), "#minecraft:is_ocean"),
        ("overworld", json!({"type":"checkerboard","biomes":"plains","preset":"overworld"}), "preset"),
        ("overworld", json!({"type":"checkerboard","biomes":["plains","the_end"]}), "biomes[1]"),
        ("end", json!({"type":"checkerboard","biomes":["end_barrens","plains"]}), "biomes[1]"),
        ("nether", fixed.clone(), "plains"),
        ("overworld", multi(json!([])), "biomes"),
        ("overworld", multi(json!([valid, entry("plains", json!(3))])), "temperature"),
        ("overworld", multi(json!([valid, entry("desert", json!(0))])), "overlap"),
        ("overworld", multi(json!([entry("desert", json!([-1, 0.1])), entry("plains", json!([0, 1]))])), "overlap"),
        ("overworld", multi(json!([entry("custom:unknown", json!(0))])), "custom:unknown"),
        ("nether", multi(json!([entry("forest", json!(0))])), "forest"),
    ] {
        bad(noise(settings, source), field);
    }
    for scale in [json!(-1), json!(63), json!(0.1), json!(null), json!("5")] {
        bad(noise("overworld", json!({"type":"checkerboard","biomes":["desert"],"scale":scale})), "scale");
    }
    for path in ["", "/parameters", "/parameters/depth"] {
        let mut row = valid.clone();
        row["parameters"]["depth"] = json!({"min":0, "max":1});
        row.pointer_mut(path).unwrap()["features"] = json!([]);
        bad(noise("overworld", multi(json!([row]))), "features");
    }
    for key in ["temperature", "humidity", "continentalness", "erosion", "depth", "weirdness", "offset"] {
        let mut row = valid.clone();
        row["parameters"].as_object_mut().unwrap().remove(key);
        bad(noise("overworld", multi(json!([row]))), key);
    }
    for interval in [json!([1, 0]), json!([0]), json!({"min":-1}), json!([0, 1, 2]), json!(false)] {
        bad(noise("overworld", multi(json!([entry("plains", interval)]))), "temperature");
    }
    for offset in [json!(-0.1), json!(1.01), json!([0, 1])] {
        let mut row = valid.clone();
        row["parameters"]["offset"] = offset;
        bad(noise("overworld", multi(json!([row]))), "offset");
    }
    for settings in [json!("caves"), json!("foreign:noise"), json!({"sea_level":0})] {
        let mut generator = noise("overworld", fixed.clone());
        generator["settings"] = settings;
        bad(generator, "settings");
    }
    for (settings, source) in [
        ("end", json!({"type":"the_end"})),
        ("nether", json!({"type":"multi_noise","preset":"nether"})),
        ("large_biomes", fixed.clone()),
    ] {
        let mut generator = noise(settings, source);
        generator["features"] = json!([]);
        bad(generator, "features");
    }
    bad(json!({"type":"debug","biome_source":fixed}), "biome_source");
    bad(json!({"type":"flat","settings":{"layers":[],"features":["custom:tree"]}}), "boolean");
}
