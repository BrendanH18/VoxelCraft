//! The v1.0 second gap round's building-block track (R4) against Java 26.3's
//! `building_blocks.json` (from `tools/extract_java_building_block_fixtures.py`,
//! which runs `tools/JavaBuildingBlockVectors.java` on the pinned server jar):
//! every registered state's fire odds and lava ignition (`FireBlock.bootStrap`,
//! `ignitedByLava`), which blocks are waterloggable, which sides fences,
//! walls and panes join each block on, and the biomes where fire burns out
//! sooner. Java IDs come from `sounds.json`'s block names, as in
//! `tests/java_sounds.rs`.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;
use voxelcraft::java_registry::state_java_ids;
use voxelcraft::world::biome::Biome;
use voxelcraft::world::block::{Block, Facing, STATE_CAPACITY};
use voxelcraft::world::redstone_blocks::{self as r, Component};
use voxelcraft::world::shape::{fence_connects, pane_connects_on, wall_connects};
use voxelcraft::world::slab_stair_states::{self as ss, SlabType, StairShape};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/java/26.3/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every registered state that is a state of a Java block, with that block's ID.
fn resolved() -> Vec<(Block, String)> {
    let sounds = fixture("sounds.json");
    let names = sounds["block_names"].as_object().unwrap();
    let ids = state_java_ids(names.iter().map(|(id, n)| (id.as_str(), n.as_str().unwrap())));
    (0..STATE_CAPACITY as u16)
        .map(Block)
        .filter(|b| !b.name().is_empty())
        .filter_map(|b| ids.get(b.name()).map(|id| (b, id.clone())))
        .collect()
}

#[test]
fn every_state_burns_as_fire_block_bootstrap_says() {
    let java = fixture("building_blocks.json");
    let fire = java["fire"].as_object().unwrap();
    let lava: BTreeSet<&str> =
        java["ignited_by_lava"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let mut wrong = BTreeMap::new();
    let mut lava_wrong = BTreeMap::new();
    let states = resolved();
    assert!(states.len() > 10_000, "{}", states.len());
    for (b, id) in &states {
        let expected = match fire.get(id.as_str()) {
            // `getIgniteOdds`/`getBurnOdds`: a waterlogged state never burns.
            Some(_) if b.is_waterlogged() && b.waterloggable() => (0, 0),
            Some(v) => (v[0].as_u64().unwrap() as u8, v[1].as_u64().unwrap() as u8),
            None => (0, 0),
        };
        if b.fire_odds() != expected {
            let line = format!("{id} ({}, state {}): ours {:?}, Java {expected:?}", b.name(), b.0, b.fire_odds());
            wrong.entry(id.clone()).or_insert(line);
        }
        if b.ignited_by_lava() != lava.contains(id.as_str()) {
            let line = format!("{id} ({}, state {}): ours {}", b.name(), b.0, b.ignited_by_lava());
            lava_wrong.entry(id.clone()).or_insert(line);
        }
    }
    let lines = |m: &BTreeMap<String, String>| m.values().cloned().collect::<Vec<_>>().join("\n");
    assert!(
        wrong.is_empty() && lava_wrong.is_empty(),
        "{} blocks burn unlike Java:\n{}\n{} blocks take lava fire unlike Java:\n{}",
        wrong.len(),
        lines(&wrong),
        lava_wrong.len(),
        lines(&lava_wrong)
    );
}

#[test]
fn fire_burns_out_sooner_in_javas_biomes() {
    let java = fixture("building_blocks.json");
    let listed: BTreeSet<&str> =
        java["increased_fire_burnout"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let ours: BTreeSet<&str> = Biome::ALL.into_iter().filter(|b| b.increased_fire_burnout()).map(Biome::name).collect();
    assert_eq!(ours, listed);
    // The tick constants the extractor found in `FireBlock`'s bytecode, which
    // `world::fire` uses (see its tests for the values).
    assert_eq!(java["fire_rules"].as_array().unwrap().len(), 7);
}

/// Blocks whose wet and dry forms VoxelCraft treats differently from Java's
/// `WATERLOGGED` property, each with its reason. Empty: none.
const WATERLOG_EXCEPTIONS: &[(&str, &str)] = &[];

#[test]
fn waterloggable_blocks_match_javas_waterlogged_property() {
    let java = fixture("building_blocks.json");
    let waterlogged: BTreeSet<&str> =
        java["water"]["waterlogged"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let exceptions: HashMap<&str, &str> = WATERLOG_EXCEPTIONS.iter().copied().collect();
    // Per Java block: whether every state, or none, has a wet partner.
    let mut ours: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (b, id) in resolved() {
        // Java's double slab carries `waterlogged` but can never take water
        // (`SlabBlock.canPlaceLiquid` and `placeLiquid` refuse `DOUBLE`, and
        // `getStateForPlacement` sets it false), so ours has no wet partner.
        if ss::slab_type(b) == Some(SlabType::Double) {
            continue;
        }
        let e = ours.entry(id).or_default();
        if b.waterloggable() { e.0 += 1 } else { e.1 += 1 }
    }
    let mut wrong = Vec::new();
    for (id, (wet, dry)) in &ours {
        if exceptions.contains_key(id.as_str()) {
            continue;
        }
        let java_wet = waterlogged.contains(id.as_str());
        if (java_wet && *dry > 0) || (!java_wet && *wet > 0) {
            wrong.push(format!("{id}: Java waterlogged {java_wet}; ours {wet} with a partner, {dry} without"));
        }
    }
    assert!(wrong.is_empty(), "{} families differ:\n{}", wrong.len(), wrong.join("\n"));
    let families = ours.keys().filter(|id| waterlogged.contains(id.as_str())).count();
    println!("{families} registered Java families are waterloggable, as in Java");
    assert!(families > 300, "{families}");
}

fn facing_name(f: Facing) -> &'static str {
    match f {
        Facing::North => "north",
        Facing::East => "east",
        Facing::South => "south",
        Facing::West => "west",
    }
}

fn direction_name(d: glam::IVec3) -> &'static str {
    match (d.x, d.y, d.z) {
        (0, 0, -1) => "north",
        (1, 0, 0) => "east",
        (0, 0, 1) => "south",
        (-1, 0, 0) => "west",
        (0, 1, 0) => "up",
        _ => "down",
    }
}

/// The Java property a connection rule reads, for a VoxelCraft state.
fn property(b: Block, prop: &str) -> Option<String> {
    use voxelcraft::world::block::Shaped;
    let comp = r::component(b);
    let shaped = b.shaped();
    Some(match prop {
        "facing" => {
            // VoxelCraft's stairs face their low step and its doors the side
            // their closed panel lies on; Java's `facing` is the opposite of
            // both (the tall back, and the way the placer looked).
            if let Some(s) = ss::stairs(b) {
                facing_name(s.facing.opposite()).into()
            } else if let Some(Shaped::Door { facing, .. }) = shaped {
                facing_name(facing.opposite()).into()
            } else if let Some(s) = voxelcraft::world::wood::shelves::shelf(b) {
                facing_name(s.facing).into()
            } else {
                match (comp, shaped) {
                    (Some(Component::Trapdoor { facing, .. }), _) => facing_name(facing).into(),
                    (Some(Component::Piston { facing, .. } | Component::PistonHead { facing, .. }), _) => {
                        direction_name(r::direction(facing)).into()
                    }
                    (_, Some(Shaped::Gate { facing, .. } | Shaped::Ladder(facing))) => {
                        facing_name(facing).into()
                    }
                    _ => return None,
                }
            }
        }
        "shape" => match ss::stairs(b)?.shape {
            StairShape::Straight => "straight",
            StairShape::InnerLeft => "inner_left",
            StairShape::InnerRight => "inner_right",
            StairShape::OuterLeft => "outer_left",
            StairShape::OuterRight => "outer_right",
        }
        .into(),
        "type" => match ss::slab_type(b)? {
            SlabType::Top => "top",
            SlabType::Bottom => "bottom",
            SlabType::Double => "double",
        }
        .into(),
        "open" => match (comp, shaped) {
            (Some(Component::Trapdoor { open, .. }), _) => open.to_string(),
            (_, Some(Shaped::Gate { open, .. } | Shaped::Door { open, .. })) => open.to_string(),
            _ => return None,
        },
        "hinge" => if voxelcraft::world::mount_states::is_right_hinge(b) { "right" } else { "left" }.into(),
        "extended" => match comp {
            Some(Component::Piston { extended, .. }) => extended.to_string(),
            _ => return None,
        },
        "layers" => voxelcraft::world::overworld_blocks::snow_layers(b)?.to_string(),
        _ => return None,
    })
}

#[test]
fn fences_walls_and_panes_join_blocks_as_java_does() {
    let java = fixture("building_blocks.json");
    let mut rules: HashMap<&str, &Value> = HashMap::new();
    for group in java["connect"].as_array().unwrap() {
        for id in group["blocks"].as_array().unwrap() {
            rules.insert(id.as_str().unwrap(), group);
        }
    }
    let sides = [Facing::North, Facing::East, Facing::South, Facing::West];
    let masks = |n: Block| -> [u64; 4] {
        let mut out = [0; 4];
        for (i, &side) in sides.iter().enumerate() {
            let bit = 1 << i;
            out[0] |= if fence_connects(Block::OAK_FENCE, n, side) { bit } else { 0 };
            out[1] |= if fence_connects(Block::NETHER_BRICK_FENCE, n, side) { bit } else { 0 };
            out[2] |= if wall_connects(n, side) { bit } else { 0 };
            out[3] |= if pane_connects_on(n, side) { bit } else { 0 };
        }
        out
    };
    let mut wrong = BTreeMap::new();
    let mut unmapped = BTreeSet::new();
    let mut checked = 0;
    for (b, id) in resolved() {
        let Some(rule) = rules.get(id.as_str()) else { panic!("{id} has no connection rule") };
        let expected = if let Some(all) = rule.get("all") {
            (all.clone(), String::new())
        } else {
            let props = rule["props"].as_array().unwrap();
            let mut key = Vec::new();
            for p in props {
                let p = p.as_str().unwrap();
                match property(b, p) {
                    Some(v) => key.push(format!("{p}={v}")),
                    None => {
                        unmapped.insert(format!("{id}.{p} ({})", b.name()));
                    }
                }
            }
            if key.len() != props.len() {
                continue;
            }
            (rule["cases"][key.join(",")].clone(), key.join(","))
        };
        let (expected, key) = expected;
        let expected: Vec<u64> = expected.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        checked += 1;
        if masks(b).as_slice() != expected.as_slice() {
            let line = format!("{id} [{key}] ({}, state {}): ours {:?}, Java {expected:?}", b.name(), b.0, masks(b));
            wrong.entry(format!("{id} [{key}]")).or_insert(line);
        }
    }
    assert!(unmapped.is_empty(), "states with properties the test can't read: {unmapped:#?}");
    assert!(
        wrong.is_empty(),
        "{} block states join unlike Java ([oak fence, nether brick fence, wall, pane] masks, bit 0 north):\n{}",
        wrong.len(),
        wrong.values().cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(checked > 10_000, "{checked}");
}
