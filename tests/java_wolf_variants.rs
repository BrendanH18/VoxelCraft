//! v1.5 Track 1 against `wolf_variants.json` (extracted from the pinned
//! Java 26.3 server by `tools/extract_java_wolf_variant_fixtures.py`): the
//! nine wolf variants, their spawn conditions and biome tags, their adult
//! and baby textures and The Whole Pack's criteria, each checked both ways.
use serde_json::Value;
use std::collections::BTreeSet;
use voxelcraft::{
    content::wolf_variant::{self, WolfVariant},
    entity::model::skins,
    world::terrain::Biome,
};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/wolf_variants.json")).unwrap()
}

fn strings(v: &Value) -> BTreeSet<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_nine_variants_and_their_spawn_conditions_match_java() {
    let f = fixture();
    let variants = f["variants"].as_object().unwrap();
    let names: BTreeSet<_> = variants.keys().cloned().collect();
    assert_eq!(names, WolfVariant::ALL.iter().map(|v| v.name().to_owned()).collect());
    for (name, v) in variants {
        let ours = WolfVariant::from_name(name).unwrap();
        let conditions = v["spawn_conditions"].as_array().unwrap();
        assert_eq!(conditions.len(), 1, "{name}");
        let c = &conditions[0];
        let theirs = match (c["biome"].as_str(), c["biome_tag"].as_str()) {
            (Some(biome), None) => Some(biome.to_owned()),
            (None, Some(tag)) => Some(format!("#{tag}")),
            _ => None,
        };
        assert_eq!(ours.spawn_biomes().map(str::to_owned), theirs, "{name}");
        assert_eq!(c["priority"], if theirs.is_some() { 1 } else { 0 }, "{name}");
    }
    let tags = &f["biome_tags"];
    for (tag, ours) in [
        ("is_jungle", &wolf_variant::IS_JUNGLE),
        ("is_savanna", &wolf_variant::IS_SAVANNA),
        ("is_badlands", &wolf_variant::IS_BADLANDS),
    ] {
        assert_eq!(strings(&tags[tag]), ours.iter().map(|s| s.to_string()).collect(), "{tag}");
    }
    assert_eq!(tags.as_object().unwrap().len(), 3);
}

/// `VariantUtils.selectVariantToSpawn` over every biome the game
/// generates, worked out from the fixture alone: the priority-1 variant
/// whose biome or tag holds the biome, else the priority-0 fallback.
#[test]
fn every_biome_selects_javas_variant() {
    let f = fixture();
    let variants = f["variants"].as_object().unwrap();
    let java = |biome: &str| -> String {
        let mut best: Option<(i64, &str)> = None;
        for (name, v) in variants {
            for c in v["spawn_conditions"].as_array().unwrap() {
                let holds = match (c["biome"].as_str(), c["biome_tag"].as_str()) {
                    (Some(b), _) => b == biome,
                    (_, Some(tag)) => strings(&f["biome_tags"][tag]).contains(biome),
                    _ => true,
                };
                let priority = c["priority"].as_i64().unwrap();
                if holds && best.is_none_or(|(p, _)| priority > p) {
                    best = Some((priority, name));
                }
            }
        }
        best.unwrap().1.to_owned()
    };
    let mut seen = BTreeSet::new();
    for biome in Biome::ALL {
        let ours = wolf_variant::for_biome(biome.name());
        assert_eq!(ours.name(), java(biome.name()), "{}", biome.name());
        seen.insert(ours.name());
    }
    assert_eq!(seen.len(), 9, "every coat spawns somewhere the game generates");
}

/// `Wolf.getTexture`'s `assets` and `baby_assets`, as the atlas names them.
#[test]
fn every_coat_has_javas_wild_tame_and_angry_textures() {
    let f = fixture();
    for v in WolfVariant::ALL {
        let java = &f["variants"][v.name()];
        for (first, assets) in [(skins::WOLF, "assets"), (skins::WOLF_BABY, "baby_assets")] {
            for (i, state) in ["wild", "tame", "angry"].into_iter().enumerate() {
                let t = first + v as u16 * 3 + i as u16;
                assert_eq!(skins::java_path(t), format!("wolf/{}", java[assets][state].as_str().unwrap()));
            }
        }
    }
}

#[test]
fn the_whole_pack_names_each_coat() {
    let f = fixture();
    let criteria = f["whole_pack"].as_object().unwrap();
    assert_eq!(criteria.len(), 9);
    for (criterion, variant) in criteria {
        assert_eq!(WolfVariant::from_name(variant.as_str().unwrap()).unwrap().name(), criterion);
    }
}
