//! Expected values are Java 26.4.1's: its data in
//! `tests/fixtures/java/26.4.1/world_types.json`, and what its own
//! `PresetFlatWorldScreen.fromString` and `save` and
//! `FlatLevelGeneratorSettings.CODEC` returned for the texts below, run from
//! the official jars on 2026-12-22.

use super::*;
use crate::world::block::Block;

fn java() -> Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4.1/world_types.json")).unwrap()
}

#[test]
fn the_names_are_javas() {
    let java = java();
    let names = |key: &str| -> Vec<String> { serde_json::from_value(java[key].clone()).unwrap() };
    let sets: Vec<String> = StructureSet::ALL.iter().map(|s| s.name().to_owned()).collect();
    assert_eq!(sets, names("structure_sets"));
    let mut biomes: Vec<&str> = BiomeName::all().map(BiomeName::name).collect();
    biomes.sort_unstable();
    assert_eq!(biomes, names("biomes"));
    for name in names("biomes") {
        assert_eq!(BiomeName::parse(&format!("minecraft:{name}")).unwrap().name(), name);
    }
    assert_eq!(BiomeName::parse("mod:plains"), None);
    assert_eq!(BiomeName::parse("Plains"), None);
    assert_eq!(StructureSet::parse("minecraft:villages"), Some(StructureSet::Villages));
    assert_eq!(StructureSets::ALL.iter().count(), 21);
}

/// `flat_world_preset`, its `visible` tag, and the `world_preset`s: what the
/// game has for each is what Java's file says, and is written as it says.
#[test]
fn presets_are_javas_data() {
    let java = java();
    let order: Vec<String> = flat::presets().iter().map(|p| format!("minecraft:{}", p.id)).collect();
    assert_eq!(serde_json::to_value(order).unwrap(), java["visible_flat_presets"]);
    for p in flat::presets() {
        let file = &java["flat_presets"][p.id];
        assert_eq!(file["display"], format!("minecraft:{}", p.icon), "{}", p.id);
        assert_eq!(FlatSettings::from_json(&file["settings"]).as_ref(), Ok(&p.settings), "{}", p.id);
        // Java's list of structures keeps the order it was written in; the
        // game's follows the names.
        let mut written = p.settings.to_json();
        let mut expected = file["settings"].clone();
        for v in [&mut written, &mut expected] {
            if let Some(list) = v["structure_overrides"].as_array_mut() {
                list.sort_by_key(Value::to_string);
            }
        }
        assert_eq!(written, expected, "{}", p.id);
        assert_eq!(flat::preset(&format!("minecraft:{}", p.id)).unwrap().id, p.id);
    }
    let worlds = java["overworld_generators"].as_object().unwrap();
    for (id, generator) in worlds {
        let Some(kind) = WorldKind::preset(id) else {
            assert_eq!(id, "flat_all_dimensions");
            continue;
        };
        assert_eq!(kind.preset_name(), id);
        assert_eq!(kind.to_json(), *generator, "{id}");
        assert_eq!(WorldKind::from_json(generator), Ok(kind), "{id}");
    }
    assert_eq!(worlds.len(), 7);
}

#[test]
fn a_flat_worlds_text_reads_and_writes_as_javas() {
    let base = FlatSettings {
        layers: vec![Layer::new(3, Block::STONE)],
        biome: Biome::Desert.into(),
        lakes: true,
        features: false,
        structures: None,
    };
    let default = "minecraft:bedrock,2*minecraft:dirt,minecraft:grass_block;minecraft:plains";
    assert_eq!(FlatSettings::default().to_text(), default);
    // (text, what Java's screen shows for it afterwards; "" for the default
    // settings, structures included)
    let cases = [
        ("", ""),
        (";", ""),
        ("bedrock", "minecraft:bedrock;minecraft:plains"),
        (
            "minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;minecraft:desert",
            "minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;minecraft:desert",
        ),
        ("2*dirt;desert;ignored", "2*minecraft:dirt;minecraft:desert"),
        ("a*dirt", ""),
        ("-5*dirt,grass_block", "0*minecraft:dirt,minecraft:grass_block;minecraft:plains"),
        ("+2*dirt", "2*minecraft:dirt;minecraft:plains"),
        ("2*3*dirt", ""),
        ("dirt,", "minecraft:dirt;minecraft:plains"),
        (",dirt", ""),
        ("dirt,,stone", ""),
        (",", ""),
        ("2*dirt;nope", "2*minecraft:dirt;minecraft:plains"),
        ("2*dirt;", "2*minecraft:dirt;minecraft:plains"),
        ("2*dirt;Desert", "2*minecraft:dirt;minecraft:plains"),
        ("5000*stone,2*dirt", "4064*minecraft:stone;minecraft:plains"),
        ("4000*stone,100*dirt,5*sand", "4000*minecraft:stone,64*minecraft:dirt;minecraft:plains"),
        ("2*nope,stone", ""),
        ("2*dirt[x=1]", ""),
        (" 2*dirt", ""),
        ("2* dirt", ""),
        ("0*stone", "0*minecraft:stone;minecraft:plains"),
        ("1*stone,01*dirt", "minecraft:stone,minecraft:dirt;minecraft:plains"),
        ("9999999999*stone", ""),
        ("2*minecraft:Dirt", ""),
        ("air", "minecraft:air;minecraft:plains"),
        ("2*dirt;minecraft:the_void", "2*minecraft:dirt;minecraft:the_void"),
        ("2*dirt;minecraft:nether_wastes", "2*minecraft:dirt;minecraft:nether_wastes"),
        ("*dirt", ""),
    ];
    for (text, java) in cases {
        let read = base.with_text(text);
        if java.is_empty() {
            assert_eq!(read, FlatSettings::default(), "{text:?}");
        } else {
            assert_eq!(read.to_text(), java, "{text:?}");
            assert_eq!((read.lakes, read.features, read.structures), (true, false, None), "{text:?}");
        }
    }
    // A layer over the limit is still read, as Java does.
    assert_eq!(base.with_text("4064*stone,nope"), FlatSettings::default());
    for p in flat::presets() {
        assert_eq!(p.settings.with_text(&p.settings.to_text()), p.settings, "{}", p.id);
    }
}

#[test]
fn flat_settings_read_as_javas_codec_does() {
    let dirt = r#"{"height":2,"block":"dirt"}"#;
    // (JSON, the first error, the layers and biome Java goes on with)
    let cases = [
        ("{}".to_owned(), "No key layers in MapLike[{}]", None),
        (r#"{"layers":[]}"#.into(), "", Some(";minecraft:plains")),
        (r#"{"layers":5}"#.into(), "Not a json array: 5", None),
        (
            r#"{"layers":[{"height":5000,"block":"stone"}]}"#.into(),
            "Value 5000 outside of range [0:4064]",
            Some(";minecraft:plains"),
        ),
        (
            format!(r#"{{"layers":[{{"height":-1,"block":"stone"}},{dirt}]}}"#),
            "Value -1 outside of range [0:4064]",
            Some("2*minecraft:dirt;minecraft:plains"),
        ),
        (
            format!(r#"{{"layers":[{{"height":1,"block":"nope"}},{dirt}]}}"#),
            "Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: minecraft:nope",
            Some("2*minecraft:dirt;minecraft:plains"),
        ),
        (
            format!(r#"{{"layers":[{{"block":"dirt"}},{dirt}]}}"#),
            r#"No key height in MapLike[{"block":"dirt"}]"#,
            Some("2*minecraft:dirt;minecraft:plains"),
        ),
        (format!(r#"{{"layers":[{dirt}],"lakes":1}}"#), "Not a boolean: 1", Some("2*minecraft:dirt;minecraft:plains")),
        (
            r#"{"layers":[{"height":4000,"block":"dirt"},{"height":4000,"block":"stone"}],"biome":"desert"}"#.into(),
            "Sum of layer heights is > 4064",
            // Java goes on with both layers whole, higher than any world.
            Some("4000*minecraft:dirt,64*minecraft:stone;minecraft:desert"),
        ),
        (
            r#"{"layers":[{"height":2.7,"block":"dirt"}],"biome":"nope"}"#.into(),
            "",
            Some("2*minecraft:dirt;minecraft:plains"),
        ),
    ];
    for (json, error, kept) in cases {
        let read = FlatSettings::read(&serde_json::from_str(&json).unwrap());
        assert_eq!(read.errors.first().map_or("", String::as_str), error, "{json}");
        assert_eq!(read.settings.map(|s| s.to_text()).as_deref(), kept, "{json}");
    }
    let structures = |list: &str| {
        let v = serde_json::from_str(&format!(r#"{{"layers":[{dirt}],"structure_overrides":{list}}}"#)).unwrap();
        (FlatSettings::read(&v).settings.unwrap().structures, FlatSettings::from_json(&v).is_ok())
    };
    assert_eq!(structures(r#""villages""#), (Some(StructureSets::of(&[StructureSet::Villages])), true));
    assert_eq!(structures("[]"), (Some(StructureSets::NONE), true));
    // One unknown set and Java drops the list: every structure. A saved
    // world refuses it.
    assert_eq!(structures(r#"["villages","nope"]"#), (None, false));
    assert_eq!(structures(r##""#villages""##), (None, false));
}

/// A layer's id is one of Java's or a mod's. The game's own names, which its
/// commands take, are unknown to Java's `BuiltInRegistries.BLOCK`, and a
/// text with one of them gives the default settings.
#[test]
fn layers_go_by_javas_block_ids() {
    let java = crate::java_registry::registry_names()["blocks"].as_object().unwrap();
    let read = |id: &str| {
        let v = json!({"layers": [{"block": id, "height": 1}]});
        FlatSettings::from_json(&v).map(|s| s.layers[0])
    };
    let mut known = 0;
    let mut others = Vec::new();
    for id in java.keys() {
        let Ok(layer) = read(id) else { continue };
        known += 1;
        assert_eq!(read(&layer.id()), Ok(layer), "{id}");
        if layer.id() != format!("minecraft:{id}") {
            others.push(id.as_str());
        }
    }
    assert!(known > 1000, "{known} blocks");
    // One block here for what Java has two or three of.
    assert_eq!(others, ["cave_air", "soul_wall_torch", "void_air", "wall_torch"]);
    let edited = FlatSettings { lakes: true, ..Default::default() };
    let mut own = 0;
    for id in (0..=u8::MAX).map(|i| Block(i.into()).name().replace(' ', "_")).filter(|n| !java.contains_key(n)) {
        own += usize::from(crate::commands::blocks::state_codec(&json!(id), "block").is_ok());
        assert!(read(&id).is_err(), "{id}");
        assert_eq!(edited.with_text(&id), FlatSettings::default(), "{id}");
    }
    assert!(own > 5, "the commands take {own} of the game's own names");
    assert!(crate::commands::blocks::state_codec(&json!("grass"), "block").is_ok());
}

fn some_options() -> Vec<WorldOptions> {
    let mut all: Vec<WorldOptions> = [
        WorldKind::Default,
        WorldKind::LargeBiomes,
        WorldKind::Amplified,
        WorldKind::SingleBiome(Biome::IceCaves.into()),
        WorldKind::Flat(FlatSettings { structures: None, ..Default::default() }),
        WorldKind::Debug,
    ]
    .into_iter()
    .chain(flat::presets().iter().map(|p| WorldKind::Flat(p.settings.clone())))
    .map(WorldOptions::new)
    .collect();
    let off: Vec<WorldOptions> = all.iter().map(|o| WorldOptions { structures: false, ..o.clone() }).collect();
    all.extend(off);
    all
}

#[test]
fn options_survive_a_level_file_and_a_packet() {
    for o in some_options() {
        o.check().unwrap();
        let mut props = BTreeMap::from([("name".to_owned(), "World".to_owned())]);
        o.to_props(&mut props);
        assert!(props.values().all(|v| !v.contains('\n')));
        assert_eq!(WorldOptions::from_props(&props), Ok(o.clone()));
        assert_eq!(WorldOptions::from_text(&o.to_text()), Ok(o.clone()));
        // A default world's file says nothing new.
        assert_eq!(props.len() == 1, o == WorldOptions::default(), "{o:?}");
        // Writing a default world's over it leaves nothing behind.
        WorldOptions::default().to_props(&mut props);
        assert_eq!(props.len(), 1);
    }
    let mut props = BTreeMap::new();
    WorldOptions::new(WorldKind::Flat(FlatSettings::default())).to_props(&mut props);
    assert_eq!(
        props[TYPE_KEY],
        r#"{"settings":{"biome":"minecraft:plains","features":false,"lakes":false,"layers":[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:dirt","height":2},{"block":"minecraft:grass_block","height":1}],"structure_overrides":["minecraft:strongholds","minecraft:villages"]},"type":"minecraft:flat"}"#
    );
}

#[test]
fn options_that_cannot_be_read_are_refused() {
    let with = |key: &str, value: &str| {
        WorldOptions::from_props(&BTreeMap::from([(key.to_owned(), value.to_owned())])).unwrap_err()
    };
    let flat = |settings: &str| format!(r#"{{"type":"minecraft:flat","settings":{settings}}}"#);
    let noise = |source: &str, settings: &str| {
        format!(r#"{{"type":"minecraft:noise","biome_source":{source},"settings":"{settings}"}}"#)
    };
    let climate = r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#;
    for bad in [
        String::new(),
        "flat".into(),
        "{}".into(),
        "[1]".into(),
        r#"{"type":"minecraft:flat"}"#.into(),
        r#"{"type":"minecraft:caves"}"#.into(),
        r#"{"type":"some_mod:flat"}"#.into(),
        flat(r#"{"layers":[{"height":1,"block":"minecraft:from_a_later_version"}]}"#),
        flat(r#"{"layers":[],"biome":"minecraft:from_a_later_version"}"#),
        flat(r#"{"layers":[],"structure_overrides":["minecraft:from_a_later_version"]}"#),
        flat(r#"{"layers":[{"height":4064,"block":"stone"},{"height":1,"block":"stone"}]}"#),
        flat(&format!(r#"{{"layers":[{}]}}"#, vec![r#"{"height":0,"block":"air"}"#; 513].join(","))),
        noise(climate, "minecraft:caves"),
        noise(r#"{"type":"minecraft:fixed","biome":"minecraft:plains"}"#, "minecraft:amplified"),
        noise(r#"{"type":"minecraft:fixed","biome":"plane"}"#, "minecraft:overworld"),
        noise(r#"{"type":"minecraft:multi_noise","preset":"minecraft:nether"}"#, "minecraft:overworld"),
        format!("{}{}", noise(climate, "minecraft:overworld"), " ".repeat(MAX_TEXT)),
    ] {
        let error = with(TYPE_KEY, &bad);
        assert!(error.starts_with("world_type: ") && error.len() < 400, "{bad} gives {error}");
        assert!(bad.is_empty() || WorldOptions::from_text(&bad).is_err());
        assert!(
            WorldOptions::from_text(&format!(r#"{{"generate_structures":true,"generator":{bad}}}"#)).is_err(),
            "{bad}"
        );
    }
    assert!(with(STRUCTURES_KEY, "no").contains("generate_structures"));
}

/// Java's Single Biome screen lists the whole registry, the Nether, the End
/// and The Void included, and so may a flat world name any of it.
#[test]
fn every_biome_can_be_an_overworlds_only_one() {
    assert_eq!(BiomeName::all().count(), 68, "26.4.1's `worldgen/biome`");
    for name in BiomeName::all() {
        for kind in [WorldKind::SingleBiome(name), WorldKind::Flat(FlatSettings { biome: name, ..Default::default() })]
        {
            let options = WorldOptions::new(kind);
            assert_eq!(options.check(), Ok(()), "{}", name.name());
            assert_eq!(WorldOptions::from_text(&options.to_text()), Ok(options));
        }
        assert_eq!(name.overworld().map(|b| b.name()), Some(name.name()));
    }
}

/// What a later version adds to a world's options may change its land, and
/// this one would drop it at the next save: such a world stays closed. A
/// server's settings pass over it, as Java's codec does.
#[test]
fn options_with_something_unknown_in_them_are_refused() {
    let flat = |settings: &str| format!(r#"{{"type":"minecraft:flat","settings":{settings}}}"#);
    let noise = |more: &str, source: &str| {
        format!(r#"{{"type":"minecraft:noise","settings":"minecraft:overworld"{more},"biome_source":{source}}}"#)
    };
    let climate = r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#;
    let plains = r#"{"type":"minecraft:fixed","biome":"minecraft:plains"}"#;
    let props = |text: &str| WorldOptions::from_props(&BTreeMap::from([(TYPE_KEY.to_owned(), text.to_owned())]));
    for good in
        [noise("", climate), noise("", plains), flat(r#"{"layers":[]}"#), r#"{"type":"minecraft:debug"}"#.into()]
    {
        assert!(props(&good).is_ok(), "{good}");
    }
    for bad in [
        noise(r#","later":1"#, climate),
        noise("", r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld","later":1}"#),
        noise("", r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld","biome":"minecraft:plains"}"#),
        noise("", r#"{"type":"minecraft:fixed","biome":"minecraft:plains","later":1}"#),
        flat(r#"{"layers":[],"later":1}"#),
        flat(r#"{"layers":[{"block":"stone","height":1,"later":1}]}"#),
        r#"{"type":"minecraft:flat","settings":{"layers":[]},"later":1}"#.into(),
        r#"{"type":"minecraft:debug","later":1}"#.into(),
    ] {
        assert!(props(&bad).is_err(), "{bad}");
    }
    let later = r#"{"generate_structures":true,"generator":{"type":"minecraft:debug"},"later":1}"#;
    assert!(WorldOptions::from_text(later).is_err());
    let v = serde_json::from_str(r#"{"layers":[{"block":"stone","height":1,"later":1}],"later":1}"#).unwrap();
    let read = FlatSettings::read(&v);
    assert!(read.errors.is_empty() && read.ignored.is_empty(), "{read:?}");
}

/// The error of a world or of a host's options is shown on a screen, and a
/// host's can be 60,000 bytes of mistakes.
#[test]
fn the_error_of_bad_options_is_short() {
    let id = "x".repeat(500);
    let layers = vec![format!(r#"{{"block":"{id}","height":1}}"#); 100].join(",");
    for settings in [
        format!(r#"{{"layers":[{layers}]}}"#),
        format!(r#"{{"layers":"{}"}}"#, "y".repeat(50_000)),
        format!(r#"{{"layers":[],"biome":"{}"}}"#, "é".repeat(20_000)),
        format!(r#"{{"layers":[],"{}":1}}"#, "z".repeat(50_000)),
    ] {
        let text = format!(r#"{{"generate_structures":true,"generator":{{"type":"flat","settings":{settings}}}}}"#);
        let error = WorldOptions::from_text(&text).unwrap_err();
        assert!(!error.is_empty() && error.len() < 500, "{} bytes", error.len());
    }
    for generator in [
        format!(r#"{{"type":"{}"}}"#, "x".repeat(50_000)),
        format!(
            r#"{{"type":"noise","settings":"overworld","biome_source":{{"type":"fixed","biome":"{}"}}}}"#,
            "x".repeat(50_000)
        ),
        format!(
            r#"{{"type":"noise","settings":"{}","biome_source":{{"type":"fixed","biome":"plains"}}}}"#,
            "x".repeat(50_000)
        ),
    ] {
        let text = format!(r#"{{"generate_structures":true,"generator":{generator}}}"#);
        let error = WorldOptions::from_text(&text).unwrap_err();
        assert!(!error.is_empty() && error.len() < 500, "{} bytes", error.len());
    }
}

#[test]
fn the_structure_switch_and_a_flat_worlds_choice() {
    use StructureSet::*;
    let ask = |o: &WorldOptions, d| o.structure_sets(d);
    let flat = WorldOptions::new(WorldKind::Flat(FlatSettings::default()));
    let two = StructureSets::of(&[Strongholds, Villages]);
    assert_eq!(ask(&flat, Dimension::Overworld), two);
    assert_eq!(two.iter().collect::<Vec<_>>(), [Strongholds, Villages]);
    // The choice is the Overworld generator's alone.
    assert_eq!(ask(&flat, Dimension::Nether), StructureSets::ALL);
    assert_eq!(ask(&WorldOptions::default(), Dimension::End), StructureSets::ALL);
    for kind in [WorldKind::Default, flat.kind.clone()] {
        let off = WorldOptions { kind, structures: false };
        for d in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            assert_eq!(ask(&off, d), StructureSets::NONE);
        }
    }
}

#[test]
fn the_bonus_chest_is_kept_pending_until_it_stands() {
    let mut props = BTreeMap::new();
    BonusChest::Off.to_props(&mut props);
    assert!(props.is_empty());
    for b in [BonusChest::Pending, BonusChest::Placed, BonusChest::Off] {
        b.to_props(&mut props);
        assert_eq!(BonusChest::from_props(&props), b);
    }
    assert!(BonusChest::asked(true) == BonusChest::Pending && BonusChest::Placed.wanted());
    props.insert(BONUS_CHEST_KEY.into(), "later".into());
    assert_eq!(BonusChest::from_props(&props), BonusChest::Placed);
}
