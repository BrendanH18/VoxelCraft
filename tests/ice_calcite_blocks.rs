//! v1.9 Track 1: Java 26.4's ice, snow and calcite bricks against
//! `tests/fixtures/java/26.4/ice_calcite_blocks.json`
//! (`tools/extract_java_ice_calcite_fixtures.py`): hardness, blast
//! resistance, the tool each needs, their loot (snow bricks only with a
//! shovel, a double slab two), the creative tab order, chiseled soulshale in
//! the ancient city chest and nowhere in creative, the pillar's axis, and
//! every new state through a save and reload.
use glam::IVec3;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use voxelcraft::{
    creative,
    inventory::Stack,
    item::{Item, Tier, ToolKind},
    java_registry, mining,
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        ice_calcite as ic,
        slab_stair_states::{self, SlabType},
        storage::{LevelInfo, Storage},
        terrain::Generator,
    },
};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/java/26.4/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Each fixture block's Java id and the block it resolves to.
fn blocks(facts: &Value) -> Vec<(String, Block)> {
    let names = fixture("registry_names.json");
    facts["blocks"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|id| facts["new"].as_array().unwrap().iter().any(|n| n == *id) || id.starts_with("calcite_"))
        .map(|id| {
            let english = names["blocks"][id].as_str().unwrap_or_else(|| panic!("{id} has an English name"));
            let b = java_registry::block(id, english).unwrap_or_else(|| panic!("{id} is registered"));
            (id.clone(), b)
        })
        .collect()
}

/// Every registered state with this block's name.
fn states_named(b: Block) -> Vec<Block> {
    (0..voxelcraft::world::block::STATE_CAPACITY as u16).map(Block).filter(|s| s.name() == b.name()).collect()
}

#[test]
fn every_block_is_registered_with_javas_numbers() {
    let facts = fixture("ice_calcite_blocks.json");
    let all = blocks(&facts);
    assert_eq!(all.len(), 22, "19 new blocks and calcite's stairs, slab and wall");
    let tags = &facts["block_tags"];
    let tagged = |id: &str, tag: &str| tags[id].as_array().is_some_and(|t| t.iter().any(|v| v == tag));
    for (id, b) in &all {
        let java = &facts["blocks"][id];
        for s in states_named(*b) {
            assert_eq!(f64::from(s.hardness()), java["destroy_time"].as_f64().unwrap(), "{id} #{} hardness", s.0);
            assert_eq!(
                f64::from(s.blast_resistance()),
                java["explosion_resistance"].as_f64().unwrap(),
                "{id} #{} resistance",
                s.0
            );
        }
        let tool = if tagged(id, "mineable/shovel") {
            ToolKind::Shovel
        } else {
            assert!(tagged(id, "mineable/pickaxe"), "{id} is mined with a pickaxe or shovel");
            ToolKind::Pickaxe
        };
        assert_eq!(b.best_tool(), Some(tool), "{id}");
        let requires = java["requires_correct_tool"].as_bool().unwrap();
        assert_eq!(!mining::can_harvest(*b, None), requires, "{id} by hand");
        assert!(mining::can_harvest(*b, Some(Item::tool(tool, Tier::Wood))), "{id} with a wooden {tool:?}");
        let other = if tool == ToolKind::Shovel { ToolKind::Pickaxe } else { ToolKind::Shovel };
        assert_eq!(!mining::can_harvest(*b, Some(Item::tool(other, Tier::Netherite))), requires, "{id} with {other:?}");
        // Each block makes progress faster with its tool than by hand.
        assert!(mining::break_time(*b, Some(Item::tool(tool, Tier::Iron))) < mining::break_time(*b, None), "{id}");
    }
}

#[test]
fn drops_follow_javas_loot_tables() {
    let facts = fixture("ice_calcite_blocks.json");
    let mut world = World::new_headless(Arc::new(Generator::new(264)), Default::default(), 2);
    // Item ids to counts.
    let mut drops = |b: Block, held: Option<Item>| -> BTreeMap<u16, u32> {
        world.drops.clear();
        world.spill_with_item(IVec3::ZERO, b, held.map(|i| Stack::new(i, 1)));
        let mut out = BTreeMap::new();
        for (_, s) in &world.drops {
            *out.entry(s.item.0).or_insert(0) += u32::from(s.count);
        }
        out
    };
    for (id, b) in blocks(&facts) {
        let table = &facts["loot"][&id];
        let entry = &table["pools"][0]["entries"][0];
        assert_eq!(entry["name"], *id, "{id} drops itself");
        let item = Item::from_block(b);
        let tool = if b.best_tool() == Some(ToolKind::Shovel) { ToolKind::Shovel } else { ToolKind::Pickaxe };
        let held = Some(Item::tool(tool, Tier::Iron));
        for s in states_named(b) {
            let double = slab_stair_states::slab_type(s) == Some(SlabType::Double);
            let expected = BTreeMap::from([(item.0, if double { 2 } else { 1 })]);
            assert_eq!(drops(s, held), expected, "{id} #{} with an iron {tool:?}", s.0);
        }
        let by_hand = drops(b, None);
        if facts["blocks"][&id]["requires_correct_tool"] == true {
            assert!(by_hand.is_empty(), "{id} drops nothing by hand: {by_hand:?}");
        } else {
            assert_eq!(by_hand, BTreeMap::from([(item.0, 1)]), "{id} by hand");
        }
        // The slabs' tables double a double slab; the rest survive the blast.
        let slab = id.ends_with("_slab");
        assert_eq!(entry["modifier"][0]["count"].as_u64().is_some(), slab, "{id}");
        assert_eq!(table["pools"][0]["condition"]["type"] == "survives_explosion", !slab, "{id}");
    }
    // Snow bricks: only a shovel harvests them.
    let snow = ic::SNOW_BRICKS;
    assert!(drops(snow, Some(Item::tool(ToolKind::Pickaxe, Tier::Diamond))).is_empty());
    assert_eq!(
        drops(snow, Some(Item::tool(ToolKind::Shovel, Tier::Wood))),
        BTreeMap::from([(Item::from_block(snow).0, 1)])
    );
}

#[test]
fn the_creative_tabs_list_them_in_javas_order_without_chiseled_soulshale() {
    let facts = fixture("ice_calcite_blocks.json");
    let tabs = fixture("creative_tabs.json");
    let catalogue = creative::catalogue();
    let resolved: BTreeMap<String, Block> = blocks(&facts).into_iter().collect();
    for (i, tab) in catalogue.tabs.iter().enumerate() {
        let java = tabs["tabs"].as_array().unwrap().iter().find(|t| t["id"] == tab.id.as_str()).unwrap();
        let entries = java.get("items").or_else(|| java.get("player")).map(|c| &c["display"]);
        let wanted: Vec<Item> = entries
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| e["item"].as_str())
            .map(|id| id.trim_start_matches("minecraft:"))
            .filter_map(|id| resolved.get(id).map(|&b| Item::from_block(b)))
            .collect();
        let ours: Vec<Item> = catalogue.items(i).iter().map(|s| s.item).filter(|item| wanted.contains(item)).collect();
        assert_eq!(ours, wanted, "{} tab", tab.id);
        let soulshale = Item::from_block(ic::CHISELED_SOULSHALE);
        assert!(!catalogue.items(i).iter().any(|s| s.item == soulshale), "chiseled soulshale in {}", tab.id);
    }
    let soulshale = Item::from_block(ic::CHISELED_SOULSHALE);
    assert!(!catalogue.search.iter().any(|s| s.item == soulshale));
    assert!(!creative::operator_catalogue().search.iter().any(|s| s.item == soulshale));
}

#[test]
fn ancient_city_chests_hold_chiseled_soulshale() {
    let facts = fixture("ice_calcite_blocks.json");
    let entry = facts["ancient_city"]["entries"].as_array().unwrap().iter().find(|e| e["name"] == "chiseled_soulshale");
    assert_eq!(entry.unwrap()["weight"], 3);
    let soulshale = Item::from_block(ic::CHISELED_SOULSHALE);
    let found = (0..200u64).filter(|&seed| {
        voxelcraft::world::loot::table(seed, "ancient_city").slots.iter().flatten().any(|s| s.item == soulshale)
    });
    // Weight 3 of 75 in 5 to 10 rolls: most chests hold one.
    assert!(found.count() > 50);
}

#[test]
fn the_calcite_pillar_takes_the_clicked_axis() {
    let pillar = ic::CALCITE_PILLAR;
    let placed: Vec<Block> = [IVec3::X, IVec3::Y, IVec3::Z, -IVec3::X].map(|n| ic::placed(pillar, n)).to_vec();
    assert_eq!(placed[1], pillar, "upright on a floor");
    assert_ne!(placed[0], placed[2]);
    assert_eq!(placed[0], placed[3], "either side of the x axis");
    assert_eq!(placed.iter().map(|b| b.drop()).collect::<Vec<_>>(), vec![Some(Item::from_block(pillar)); 4]);
    // A quarter turn swaps x and z; y stays.
    assert_eq!(ic::rotated(placed[0], 1), placed[2]);
    assert_eq!(ic::rotated(placed[1], 1), placed[1]);
}

#[test]
fn every_new_state_survives_a_save_and_reload() {
    let path = std::env::temp_dir().join(format!(
        "voxelcraft-ice-calcite-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    const Y: i32 = 70;
    let states: Vec<(IVec3, Block)> = ic::states()
        .enumerate()
        .map(|(i, id)| (IVec3::new((i % 24) as i32 * 2, Y, (i / 24) as i32 * 2), Block(id)))
        .collect();
    assert_eq!(states.len(), 9 + 4 * 89);
    {
        let storage = Storage::new(path.clone());
        let _lock = storage.lock().unwrap();
        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        for x in 0..3 {
            for z in 0..3 {
                world.receive_chunk(IVec3::new(x, Y.div_euclid(32), z), Arc::new(ChunkData::Uniform(Block::AIR)));
            }
        }
        for &(p, b) in &states {
            world.set_block(p, b);
            assert_eq!(world.get_block(p), Some(b), "placed {} #{} at {p}", b.name(), b.0);
        }
        storage
            .save(&LevelInfo { seed: 7, player: None, props: Default::default() }, &world.modified_chunks())
            .unwrap();
    }
    {
        let storage = Storage::new(path.clone());
        let _lock = storage.lock().unwrap();
        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        for (pos, data) in storage.load_chunks().unwrap() {
            world.receive_chunk(pos, data);
        }
        for &(p, b) in &states {
            assert_eq!(world.get_block(p), Some(b), "loaded {} #{} at {p}", b.name(), b.0);
        }
    }
    std::fs::remove_dir_all(path).unwrap();
}
