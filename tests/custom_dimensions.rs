//! Player-made levels share the seed and built-in generators, never their
//! storage identity. Only one test in this process installs a live registry.

use std::sync::Arc;

use glam::IVec3;
use serde_json::{Value, json};
use voxelcraft::datapack::{DataPacks, LoadedPack};
use voxelcraft::inventory::{Inventory, Lodestone, Stack};
use voxelcraft::item::Item;
use voxelcraft::lan::{Packet, maps};
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::custom_dimension::{self, Registry};
use voxelcraft::world::maps::{MapData, MapStorage};
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::world_type::{FlatSettings, WorldKind, WorldOptions};

const ID: &str = "example_maps:rooms/blue_box";

fn stem(kind: WorldKind) -> Value {
    json!({"type":"minecraft:overworld", "generator":kind.to_json()})
}

fn registry(id: &str, stem: Value) -> Registry {
    Registry::from_text(&json!({id:stem}).to_string()).unwrap()
}

fn pack(id: &str, files: &[(&str, Value)]) -> LoadedPack {
    LoadedPack::from_files(id, files.iter().map(|(name, value)| (name.to_string(), value.to_string().into_bytes())))
}

#[test]
fn keys_survive_world_switch_pack_removal_and_restore() {
    let low = pack("file/a", &[("example_maps/dimension/rooms/blue_box.json", stem(WorldKind::Debug))]);
    let high = pack(
        "file/b",
        &[("example_maps/dimension/rooms/blue_box.json", stem(WorldKind::Flat(FlatSettings::default())))],
    );
    let packs = DataPacks::from_packs(vec![low, high]);
    let levels = Registry::from_packs(&packs).unwrap();
    let d = levels.custom()[0];
    assert_ne!(d, Dimension::Overworld);
    assert_eq!(d.name(), ID);
    assert_eq!(d.id(), ID);
    assert!(Dimension::from_name(ID).is_none(), "inspection does not publish");
    levels.install();
    assert_eq!(Dimension::from_name(ID), Some(d));
    assert_eq!(Dimension::from_id(ID), Some(d));
    assert_eq!(voxelcraft::mods::events::level_named(ID), Some(d));
    let complete = || voxelcraft::agent::command::tab_options("/dimension example_maps:rooms/");
    assert_eq!(complete(), Some(("/dimension ".len(), vec![ID.to_owned()])));
    assert_eq!(voxelcraft::commands::complete("/execute in example_m", &[]), Some(format!("/execute in {ID}")));
    assert!(voxelcraft::commands::parses(&format!("/execute in {ID} run tp @s 0 72 0"), &[]));
    assert!(voxelcraft::commands::parses(&format!("/execute if dimension {ID} run say hello"), &[]));
    assert_eq!(Registry::from_text(&custom_dimension::active_text()).unwrap().custom(), [d]);

    let mut inventory = Inventory::with_hotbar(&[Item::DIAMOND]);
    let target = IVec3::new(-115, -53, 87);
    inventory.slots[2] =
        Some(Stack { lodestone: Some(Lodestone { target: Some((target, d)) }), ..Stack::new(Item::COMPASS, 1) });
    inventory.slots[3] = Some(Stack {
        lodestone: Some(Lodestone { target: Some((target, Dimension::Nether)) }),
        ..Stack::new(Item::COMPASS, 1)
    });
    let text = inventory.serialize();
    assert!(text.contains("-115_-53_87_nether"));
    assert_eq!(Inventory::deserialize(&text).unwrap().slots, inventory.slots);

    let mut saved = MapStorage::default();
    for level in [Dimension::Overworld, d] {
        let mut map = MapData::fresh(0, 0, 1, level, true, false);
        map.colors[42] = 73;
        saved.create(map, Item::FILLED_MAP);
    }
    let map = &saved.maps[&1];
    let packet = maps::Sent::default().update(1, map).unwrap();
    let bytes = Packet::Map(Box::new(packet)).encode().unwrap();
    let Packet::Map(received) = Packet::decode(&bytes[4..]).unwrap() else { panic!("expected a map") };
    let mut client = Default::default();
    maps::apply(&mut client, &received);
    assert_eq!(client[&1], *map);
    let mut invalid = received;
    invalid.dimension = "minecraft:the_nether".into();
    assert!(Packet::Map(invalid).encode().is_err(), "a built-in cannot use a custom map tag");

    let changed = registry(ID, stem(WorldKind::Amplified));
    changed.install();
    assert_ne!(Dimension::from_name(ID), Some(d));
    assert!(Generator::for_dimension(7, d).is_flat(), "old handle keeps its original generator");
    Registry::default().install();
    assert_eq!(Dimension::from_name(ID), None);
    assert_eq!(complete(), None);
    assert!(!voxelcraft::commands::parses(&format!("/execute in {ID} run tp @s 0 72 0"), &[]));
    let dormant = Inventory::deserialize(&text).unwrap();
    assert_eq!(dormant.slots[0], inventory.slots[0]);
    let dormant_maps = MapStorage::load(&saved.serialize()).unwrap();
    assert_eq!(dormant_maps.next_id, 2);
    assert_eq!(dormant_maps.maps[&0], saved.maps[&0]);
    assert_eq!(dormant_maps.maps[&1].dimension.name(), ID);
    assert_eq!(Dimension::from_name(ID), None, "references never activate travel");
    levels.install();
    assert_eq!(Inventory::deserialize(&dormant.serialize()).unwrap().slots, inventory.slots);
    assert_eq!(MapStorage::load(&dormant_maps.serialize()), Some(saved));
    Registry::default().install();

    // Even if an untrusted save fills the missing-key table, a new
    // world can still intern real definitions, and old keys still load.
    assert!((0..=4096).any(|n| custom_dimension::saved_reference(&format!("missing:map_{n}")).is_none()));
    let independent = registry("other:room", stem(WorldKind::Default));
    assert_eq!(independent.custom()[0].name(), "other:room");
    assert_eq!(Inventory::deserialize(&text).unwrap().slots, dormant.slots);
}

#[test]
fn sibling_levels_keep_their_own_land_even_in_a_debug_world() {
    let opts = Arc::new(WorldOptions { kind: WorldKind::Debug, structures: false });
    let root = Generator::with_options(42, Dimension::Overworld, Generation::LATEST, opts.clone());
    let flat = registry("garden:stone", stem(WorldKind::Flat(FlatSettings::default())));
    let g = root.sibling(flat.custom()[0]);
    assert!(g.is_flat() && !g.is_debug());
    assert!(Arc::ptr_eq(g.options(), &opts));
    assert!(g.sibling(Dimension::Overworld).is_debug());
    let land = g.generate(IVec3::new(0, -2, 0));
    assert_eq!(land.get(0, 0, 0), Block::BEDROCK);
    assert_eq!(land.get(0, 3, 0), Block::GRASS);
    assert_eq!(land.get(0, 4, 0), Block::AIR);
    let cases = [
        (Dimension::Overworld, stem(WorldKind::Default)),
        (
            Dimension::Nether,
            json!({"type":"the_nether","generator":{"type":"noise","settings":"nether","biome_source":{"type":"multi_noise","preset":"nether"}}}),
        ),
        (
            Dimension::End,
            json!({"type":"the_end","generator":{"type":"noise","settings":"end","biome_source":{"type":"the_end"}}}),
        ),
    ];
    for (shape, value) in cases {
        let custom = registry("garden:copy", value).custom()[0];
        let g = root.sibling(custom);
        let original = Generator::with_options(
            42,
            shape,
            Generation::LATEST,
            Arc::new(WorldOptions { structures: false, ..Default::default() }),
        );
        assert_eq!(g.shape, shape);
        assert_eq!(custom.chunk_rows(), shape.chunk_rows());
        assert_eq!(custom.coordinate_scale(), shape.coordinate_scale());
        assert_eq!(custom.has_skylight(), shape.has_skylight());
        assert_eq!(custom.other(), Dimension::Nether);
        assert_eq!(original.tint_biomes(0, 0), g.tint_biomes(0, 0));
        assert_eq!(original.snow_lines(0, 0), g.snow_lines(0, 0));
        for y in [0, 2, 4] {
            let c = IVec3::new(1, y, -1);
            assert!(ChunkData::diff(&original.generate(c), &g.generate(c), 0).is_some(), "{shape:?} at {c}");
        }
    }
    let mut cave = stem(WorldKind::Default);
    cave["type"] = "minecraft:overworld_caves".into();
    let cave = root.sibling(registry("garden:caves", cave).custom()[0]);
    assert!(cave.dimension.has_ceiling());
    assert_eq!(cave.tint_biomes(0, 0), Generator::new(42).tint_biomes(0, 0));
}

#[test]
fn a_packs_swamp_supplies_flowers_and_its_own_strongholds() {
    use voxelcraft::agent::{Agent, Command};
    use voxelcraft::commands::blocks::state_java_id;
    use voxelcraft::entity::Entities;
    use voxelcraft::world::World;

    let level = registry(
        "marsh:fen",
        json!({"type":"overworld","generator":{
            "type":"noise","settings":"overworld","biome_source":{"type":"fixed","biome":"swamp"}
        }}),
    )
    .custom()[0];
    let mut w = World::new_headless(Arc::new(Generator::new(42).sibling(level)), Default::default(), 1);
    w.load_test_column(glam::IVec2::ZERO, 99);
    let cells = || (4..28).flat_map(|x| (4..28).map(move |z| IVec3::new(x, 100, z)));
    for p in cells() {
        w.set_block(p, Block::GRASS);
    }
    for x in [8, 16, 24] {
        for z in [8, 16, 24] {
            w.apply_bone_meal(IVec3::new(x, 100, z));
        }
    }
    assert!(cells().any(|p| w.get_block(p + IVec3::Y).and_then(state_java_id) == Some("blue_orchid")));

    for structures in [true, false] {
        let g = Generator::with_options(
            42,
            level,
            Generation::LATEST,
            Arc::new(WorldOptions { structures, ..WorldOptions::default() }),
        );
        let mut world = World::new_headless(Arc::new(g), Default::default(), 1);
        let mut agent = Agent::new(glam::DVec3::new(0.5, 200., 0.5));
        agent.session.inventory.add(Item::EYE_OF_ENDER, 2);
        let result = agent.execute(Command::Place, &mut world, &mut Entities::new(42), &[]);
        assert_eq!(result.is_ok(), structures);
        assert_eq!(agent.session.inventory.get(0).unwrap().count, if structures { 1 } else { 2 });
    }
}

#[test]
fn invalid_or_unsupported_stems_are_refused_before_play() {
    let valid = stem(WorldKind::Default);
    let parse = |v: Value| Registry::from_text(&v.to_string());
    for id in ["demo:../x", "bad:world//sky", "demo:world/region", "demo:/land", "minecraft:overworld", "no_namespace"]
    {
        assert!(parse(json!({id:valid})).is_err(), "{id}");
    }
    let nested = parse(json!({"demo:a":valid, "demo:a/b":valid})).unwrap();
    let [parent, child] = nested.custom() else { panic!("expected both nested levels") };
    assert_ne!(parent, child);
    for &d in nested.custom() {
        assert_eq!(voxelcraft::optimize::dimension_colour(d), voxelcraft::optimize::CUSTOM_DIMENSION_COLOUR);
    }
    let mut bad = valid.clone();
    bad["generator"]["settings"] = "pack:own_noise".into();
    let error = parse(json!({ID:bad})).unwrap_err();
    assert!(error.contains(ID) && error.contains("generator"), "{error}");
    // The vertical range fits, but the End type requests a dragon fight.
    let bad = json!({
        "type":"minecraft:the_end",
        "generator":{"type":"noise","settings":"nether","biome_source":{"type":"fixed","biome":"nether_wastes"}}
    });
    let error = parse(json!({ID:bad})).unwrap_err();
    assert!(error.contains(ID) && error.contains("has_ender_dragon_fight requires the End generator"), "{error}");
    let extra = pack(
        "file/other",
        &[("demo/dimension/garden.json", valid.clone()), ("demo/worldgen/biome/pink.json", json!({}))],
    );
    let error = Registry::from_packs(&DataPacks::from_packs(vec![extra])).unwrap_err();
    assert!(error.contains("worldgen/biome/pink.json"), "{error}");
    assert!(error.contains("file/other"), "{error}");
    let room = pack("file/room", &[("demo/dimension/room.json", valid.clone())]);
    for folder in ["noise", "feature", "placed_feature", "density_function"] {
        let path = format!("demo/worldgen/{folder}/pink.json");
        let land = pack("file/land", &[(&path, json!({}))]);
        let packs = DataPacks::from_packs(vec![room.clone(), land]);
        let error = Registry::from_packs(&packs).unwrap_err();
        assert!(error.contains(&path) && error.contains("file/land"), "{error}");
    }
    let unrelated = pack("file/presets", &[("demo/worldgen/world_preset/other.json", json!({}))]);
    let packs = DataPacks::from_packs(vec![room, unrelated]);
    assert_eq!(Registry::from_packs(&packs).unwrap().custom()[0].id(), "demo:room");
    let entries: serde_json::Map<_, _> =
        (0..=custom_dimension::MAX_CUSTOM).map(|i| (format!("demo:d{i}"), valid.clone())).collect();
    assert!(parse(entries.into()).is_err());
    assert!(Registry::from_text(&" ".repeat(custom_dimension::MAX_TEXT + 1)).is_err());
}
